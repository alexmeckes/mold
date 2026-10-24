use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
use mesh_model::*;

fn circle(count: usize, radius: f32) -> Vec<[f32; 3]> {
    (0..count)
        .map(|i| {
            let a = i as f64 * std::f64::consts::TAU / count as f64;
            [
                (a.cos() * f64::from(radius)) as f32,
                (a.sin() * f64::from(radius)) as f32,
                0.,
            ]
        })
        .collect()
}
fn fixture(points: Vec<[f32; 3]>, faces: Vec<Vec<usize>>) -> PolyMesh {
    let mut text = String::new();
    for [x, y, z] in points {
        text.push_str(&format!("v {x} {y} {z}\n"));
    }
    for face in faces {
        text.push_str(&format!(
            "f {}\n",
            face.into_iter()
                .map(|i| (i + 1).to_string())
                .collect::<Vec<_>>()
                .join(" ")
        ));
    }
    let mut mesh = obj::import_obj(&text, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh;
    for (&id, face) in &mut mesh.faces {
        face.material = 7;
        face.shading = FaceShading::Smooth;
        for uv in &mut face.corner_uvs {
            uv[0] += id.0 as f32 * 0.01;
        }
        mesh.game_attributes
            .uv1
            .insert(id, face.corner_uvs.iter().map(|p| [p[1], p[0]]).collect());
        mesh.game_attributes
            .colors
            .insert(id, vec![[0.2, 0.3, 0.4, 1.]; face.vertices.len()]);
    }
    for edge in mesh.edges.values_mut() {
        edge.seam = true;
        edge.crease = 0.375;
    }
    mesh
}
fn ring(mesh: &PolyMesh, radius: f32) -> Vec<EdgeId> {
    mesh.edges
        .iter()
        .filter_map(|(&id, edge)| {
            edge.vertices
                .iter()
                .all(|v| {
                    let p = mesh.vertices[v];
                    ((p[0] * p[0] + p[1] * p[1]).sqrt() - radius).abs() < 1e-5
                })
                .then_some(id)
        })
        .collect()
}
fn unchanged_source(source: &PolyMesh, output: &PolyMesh) {
    for (id, position) in &source.vertices {
        assert_eq!(output.vertices[id], *position);
    }
    for (id, edge) in &source.edges {
        assert_eq!(output.edges[id], *edge);
    }
    for (id, face) in &source.faces {
        assert_eq!(output.faces[id], *face);
    }
    for (id, uv) in &source.game_attributes.uv1 {
        assert_eq!(output.game_attributes.uv1[id], *uv);
    }
    for (id, colors) in &source.game_attributes.colors {
        assert_eq!(output.game_attributes.colors[id], *colors);
    }
}

#[test]
fn actual_gpu_three_and_five_sector_fills_match_reference_and_keep_source_fields() {
    let ctx = GpuContext::new().unwrap();
    let gpu = GpuModelExecutor::new(&ctx).unwrap();
    eprintln!(
        "guided irregular fill GPU adapter: {:?}; executor: {}",
        ctx.adapter_info(),
        gpu.backend_name()
    );
    for spokes in [3, 5] {
        let count = 4 * spokes;
        let points = circle(count, 3.)
            .into_iter()
            .chain(circle(count, 4.5))
            .collect();
        let faces = (0..count)
            .map(|i| vec![i, i + count, count + (i + 1) % count, (i + 1) % count])
            .collect();
        let source = fixture(points, faces);
        let operation = Operation::GuidedIrregularQuadFill {
            edges: ring(&source, 3.),
            params: Box::new(guided_irregular_quad_fill::Params {
                boundary_anchor: [3., 0., 0.],
                anchor_tolerance: 1e-4,
                projection_normal: [0., 0., 1.],
                spoke_lengths: vec![2; spokes],
                center: Some([0.05, 0.02, 0.03]),
                iterations: 4096,
                tolerance: 1e-6,
                material: 12,
                reference: None,
            }),
        };
        let p = plan(&source, &operation).unwrap();
        let expected = evaluate_reference(&p).unwrap();
        let output = gpu.evaluate(&ctx, &p).unwrap().finish(&ctx).unwrap();
        assert_eq!(output.mesh(), &expected);
        validate(output.mesh()).unwrap();
        unchanged_source(&source, output.mesh());
        assert_eq!(p.output_roles["fill"].len(), 4 * spokes);
        assert_eq!(p.vertex_roles[&format!("poles_{spokes}")].len(), 1);
        assert!(
            p.output_roles["fill"]
                .iter()
                .all(|id| output.mesh().faces[id].vertices.len() == 4)
        );
    }
}

#[test]
fn actual_gpu_eight_to_twelve_bridge_matches_reference_and_keeps_source_fields() {
    let ctx = GpuContext::new().unwrap();
    let gpu = GpuModelExecutor::new(&ctx).unwrap();
    eprintln!(
        "adaptive quad bridge GPU adapter: {:?}; executor: {}",
        ctx.adapter_info(),
        gpu.backend_name()
    );
    let (n, m) = (8, 12);
    let points = circle(n, 1.)
        .into_iter()
        .chain(circle(m, 2.))
        .chain(circle(m, 3.))
        .collect();
    let mut faces = vec![(0..n).collect()];
    faces.extend((0..m).map(|i| vec![n + i, n + m + i, n + m + (i + 1) % m, n + (i + 1) % m]));
    let source = fixture(points, faces);
    let p = plan(
        &source,
        &Operation::AdaptiveQuadBridge {
            first: ring(&source, 1.),
            second: ring(&source, 2.),
            params: Box::new(adaptive_quad_bridge::Params {
                first_anchor: [1., 0., 0.],
                second_anchor: [2., 0., 0.],
                anchor_tolerance: 1e-4,
                transition_starts: vec![],
            }),
        },
    )
    .unwrap();
    let expected = evaluate_reference(&p).unwrap();
    let output = gpu.evaluate(&ctx, &p).unwrap().finish(&ctx).unwrap();
    assert_eq!(output.mesh(), &expected);
    validate(output.mesh()).unwrap();
    unchanged_source(&source, output.mesh());
    assert_eq!(p.output_roles["bridge"].len(), 22);
    assert!(
        p.output_roles["bridge"]
            .iter()
            .all(|id| output.mesh().faces[id].vertices.len() == 4)
    );
}
