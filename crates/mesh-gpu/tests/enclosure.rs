//! Independent complete enclosure proof through the actual GPU executor.
use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
use mesh_model::*;
fn run(
    gpu: &GpuModelExecutor,
    ctx: &GpuContext,
    source: &PolyMesh,
    op: Operation,
) -> (PolyMesh, OperationPlan) {
    let p = plan(source, &op).unwrap();
    let reference = evaluate_reference(&p).unwrap();
    let candidate = gpu.evaluate(ctx, &p).unwrap();
    let snapshot = candidate.finish(ctx).unwrap();
    let actual = snapshot.mesh().clone();
    assert!(gpu.backend_name().contains("wgpu"));
    assert!(snapshot.stats().geometry_readback_bytes > 0);
    assert_eq!(actual.faces, reference.faces);
    assert_eq!(actual.edges, reference.edges);
    assert_eq!(actual.next_id, reference.next_id);
    assert_eq!(
        actual.vertices.keys().collect::<Vec<_>>(),
        reference.vertices.keys().collect::<Vec<_>>()
    );
    for (v, p) in &actual.vertices {
        for k in 0..3 {
            assert!(
                (p[k] - reference.vertices[v][k]).abs() <= 2e-6,
                "{v:?} {p:?} vs {:?}",
                reference.vertices[v]
            );
        }
    }
    for (f, face) in &actual.faces {
        assert_eq!(
            face.corner_uvs
                .iter()
                .flatten()
                .map(|v| v.to_bits())
                .collect::<Vec<_>>(),
            reference.faces[f]
                .corner_uvs
                .iter()
                .flatten()
                .map(|v| v.to_bits())
                .collect::<Vec<_>>()
        );
    }
    validate(&actual).unwrap();
    (actual, p)
}
fn volume(m: &PolyMesh) -> f64 {
    let t = triangulate(m).unwrap();
    t.mesh
        .triangles
        .iter()
        .map(|tri| {
            let [a, b, c] = tri.map(|i| t.mesh.positions[i as usize].map(f64::from));
            (a[0] * (b[1] * c[2] - b[2] * c[1])
                + a[1] * (b[2] * c[0] - b[0] * c[2])
                + a[2] * (b[0] * c[1] - b[1] * c[0]))
                / 6.
        })
        .sum()
}
#[test]
fn actual_gpu_enclosure_bevel_and_attributes_match_reference() {
    let ctx = GpuContext::new().unwrap();
    let gpu = GpuModelExecutor::new(&ctx).unwrap();
    let (base, _) = run(
        &gpu,
        &ctx,
        &PolyMesh::default(),
        Operation::Primitive(Primitive::Box { size: [4., 3., 2.] }),
    );
    let cap = select_normal(&base, [0., 0., 1.], 0.999).unwrap()[0];
    let (inset, _) = run(
        &gpu,
        &ctx,
        &base,
        Operation::Inset {
            face: cap,
            distance: 0.25,
        },
    );
    let (cavity, _) = run(
        &gpu,
        &ctx,
        &inset,
        Operation::Extrude {
            faces: vec![cap],
            offset: [0., 0., -1.25],
        },
    );
    let edge = *cavity
        .edges
        .iter()
        .find(|(_, e)| {
            e.vertices
                .iter()
                .all(|v| cavity.vertices[v][2] == -1. && cavity.vertices[v][1] == -1.5)
        })
        .unwrap()
        .0;
    let (beveled, p) = run(&gpu, &ctx, &cavity, Operation::Bevel { edge, width: 0.1 });
    let bevel_face = p.output_roles["bevel_faces"][0];
    let (painted, _) = run(
        &gpu,
        &ctx,
        &beveled,
        Operation::SetMaterial {
            faces: vec![cap, bevel_face],
            material: 23,
        },
    );
    let protected = *painted.edges.keys().next().unwrap();
    let (tagged, _) = run(
        &gpu,
        &ctx,
        &painted,
        Operation::SetEdgeAttributes {
            edges: vec![protected],
            seam: true,
            crease: 0.625,
        },
    );
    let uv = vec![[-0.0, 0.125], [2., 0.125], [2., 1.5], [-0.0, 1.5]];
    let (final_mesh, _) = run(
        &gpu,
        &ctx,
        &tagged,
        Operation::SetCornerUvs { face: cap, uvs: uv },
    );
    assert_eq!(final_mesh.faces[&cap].material, 23);
    assert_eq!(final_mesh.faces[&bevel_face].material, 23);
    assert!(final_mesh.edges[&protected].seam);
    assert_eq!(final_mesh.edges[&protected].crease, 0.625);
    let expected = 24. - 3.5 * 2.5 * 1.25 - 0.5 * 0.1 * 0.1 * 4.;
    assert!((volume(&final_mesh) - expected).abs() < 1e-4);
    for axis in 0..3 {
        let low = final_mesh
            .vertices
            .values()
            .map(|p| p[axis])
            .fold(f32::INFINITY, f32::min);
        let high = final_mesh
            .vertices
            .values()
            .map(|p| p[axis])
            .fold(f32::NEG_INFINITY, f32::max);
        assert_eq!([low, high], [[-2., 2.], [-1.5, 1.5], [-1., 1.]][axis]);
    }
    assert!(
        spatial::check_intersections(&final_mesh)
            .unwrap()
            .is_empty()
    );
    // Forge geometry after an otherwise valid plan. Neither executor may certify
    // an intersecting result merely because the topology template was valid.
    let vertices = final_mesh.faces[&cap].vertices.clone();
    let mut invalid = plan(
        &final_mesh,
        &Operation::Transform {
            vertices: vertices.clone(),
            matrix: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
            offset: [0.; 3],
        },
    )
    .unwrap();
    for recipe in &mut invalid.positions {
        if vertices.contains(&recipe.vertex) {
            recipe.offset[2] = -2.;
        }
    }
    assert!(matches!(
        evaluate_reference(&invalid),
        Err(ModelError::Intersection { .. })
    ));
    let candidate = gpu.evaluate(&ctx, &invalid).unwrap();
    assert!(candidate.finish(&ctx).is_err());
}
