use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
use mesh_model::*;

#[test]
fn actual_gpu_selective_grid_matches_reference_and_independent_box_geometry() {
    let ctx = GpuContext::new().unwrap();
    let gpu = GpuModelExecutor::new(&ctx).unwrap();
    eprintln!(
        "face subdivision actual GPU adapter: {:?}; backend: {}",
        ctx.adapter_info(),
        gpu.backend_name()
    );
    let mut source = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box { size: [2.; 3] }),
        )
        .unwrap(),
    )
    .unwrap();
    let top = *source
        .faces
        .iter()
        .find(|(_, f)| f.vertices.iter().all(|v| source.vertices[v][2] == 1.))
        .unwrap()
        .0;
    source.faces.get_mut(&top).unwrap().shading = FaceShading::Smooth;
    for (&id, face) in &mut source.faces {
        face.material = 7;
        source
            .game_attributes
            .uv1
            .insert(id, face.corner_uvs.clone());
        source
            .game_attributes
            .colors
            .insert(id, vec![[0.2, 0.4, 0.8, 1.]; face.vertices.len()]);
    }
    for edge in source.edges.values_mut() {
        edge.seam = true;
        edge.crease = 0.75;
    }
    let p = plan(
        &source,
        &Operation::SubdivideFaces {
            faces: vec![top],
            segments: 3,
        },
    )
    .unwrap();
    let expected = evaluate_reference(&p).unwrap();
    let actual = gpu.execute(&ctx, &p).unwrap();
    assert_eq!(actual, expected);
    validate(&actual).unwrap();
    assert_eq!(actual.faces.len(), 14);
    assert_eq!(p.output_roles["faces"].len(), 9);
    assert_eq!(p.output_roles["conformed"].len(), 4);
    assert!(
        actual
            .vertices
            .values()
            .all(|p| p.iter().all(|v| (-1. ..=1.).contains(v)))
    );
    let tri = triangulate(&actual).unwrap();
    let mut area = 0.;
    let mut volume = 0.;
    for triangle in tri.mesh.triangles {
        let [a, b, c] = triangle.map(|i| tri.mesh.positions[i as usize].map(f64::from));
        let cross = |a: [f64; 3], b: [f64; 3]| {
            [
                a[1] * b[2] - a[2] * b[1],
                a[2] * b[0] - a[0] * b[2],
                a[0] * b[1] - a[1] * b[0],
            ]
        };
        let normal = cross(
            std::array::from_fn(|k| b[k] - a[k]),
            std::array::from_fn(|k| c[k] - a[k]),
        );
        area += normal.iter().map(|v| v * v).sum::<f64>().sqrt() / 2.;
        volume += a
            .into_iter()
            .zip(cross(b, c))
            .map(|(a, b)| a * b)
            .sum::<f64>()
            / 6.;
    }
    assert!((area - 24.).abs() < 1e-6);
    assert!((volume - 8.).abs() < 1e-6);
    source.game_attributes = Default::default();
    let triangles = evaluate_reference(
        &plan(
            &source,
            &Operation::FaceSplit {
                face: top,
                a: source.faces[&top].vertices[0],
                b: source.faces[&top].vertices[2],
            },
        )
        .unwrap(),
    )
    .unwrap();
    let selected = triangles
        .faces
        .iter()
        .filter(|(_, f)| f.vertices.iter().all(|v| triangles.vertices[v][2] == 1.))
        .map(|(&id, _)| id)
        .collect();
    let p = plan(
        &triangles,
        &Operation::SubdivideFaces {
            faces: selected,
            segments: 3,
        },
    )
    .unwrap();
    assert_eq!(
        gpu.execute(&ctx, &p).unwrap(),
        evaluate_reference(&p).unwrap()
    );
}
