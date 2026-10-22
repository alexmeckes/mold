use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
use mesh_model::{surface_attach::*, *};
#[test]
fn gpu_rotates_attributed_scaled_source_onto_actual_selected_contact() {
    let ctx = GpuContext::new().unwrap();
    let gpu = GpuModelExecutor::new(&ctx).unwrap();
    let m = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box { size: [0.2; 3] }),
        )
        .unwrap(),
    )
    .unwrap();
    let faces = m.faces.keys().copied().collect::<Vec<_>>();
    let mut m = evaluate_reference(
        &plan(
            &m,
            &Operation::LinearArray {
                faces: faces.clone(),
                offset: [0., 0., -3.],
                count: 2,
            },
        )
        .unwrap(),
    )
    .unwrap();
    let source_vertices = faces
        .iter()
        .flat_map(|f| m.faces[f].vertices.iter().copied())
        .collect::<std::collections::BTreeSet<_>>();
    for (v, p) in &mut m.vertices {
        if source_vertices.contains(v) {
            let [x, y, z] = *p;
            *p = [
                1.5 * x * 0.8 - 0.7 * y * 0.6,
                1.5 * x * 0.6 + 0.7 * y * 0.8,
                z * 0.5,
            ];
        } else {
            let [x, y, z] = *p;
            let z = z + 3.;
            *p = [x, 0.8 * y - 0.6 * z, 0.6 * y + 0.8 * z - 3.];
        }
    }
    for id in &faces {
        let f = m.faces.get_mut(id).unwrap();
        f.material = 9;
        f.shading = FaceShading::Smooth;
        f.corner_uvs.fill([0.1, 0.9]);
        m.game_attributes
            .uv1
            .insert(*id, vec![[0.2, 0.7]; f.vertices.len()]);
        m.game_attributes
            .colors
            .insert(*id, vec![[0.2, 0.3, 0.4, 1.]; f.vertices.len()]);
    }
    for e in m.edges.values_mut() {
        if e.vertices.iter().all(|v| source_vertices.contains(v)) {
            e.seam = true;
            e.crease = 0.75;
        }
    }
    let target_faces = m
        .faces
        .keys()
        .filter(|f| !faces.contains(f))
        .copied()
        .collect::<Vec<_>>();
    let p = SurfaceAttachParams {
        samples: vec![[0., -0.66, -2.12]],
        projection: conform::Projection::Nearest,
        max_distance: 2.,
        normal_offset: 0.03,
        anchor: [0., 0., -0.05],
        source_forward: [0.8, 0.6, 0.],
        source_up: [0., 0., 1.],
        target_forward: [1., 0., 0.],
        normal_policy: conform::NormalPolicy::HitTriangle,
        ambiguity: conform::AmbiguityPolicy::Canonical,
        keep_original: false,
    };
    let report = inspect_contacts(&m, &target_faces, &p).unwrap();
    let hit = report.samples[0].as_ref().unwrap();
    let planned = plan(
        &m,
        &Operation::SurfaceAttach {
            faces,
            target_faces,
            params: p,
        },
    )
    .unwrap();
    let expected = evaluate_reference(&planned).unwrap();
    let actual = gpu.execute(&ctx, &planned).unwrap();
    assert_eq!(actual.faces, expected.faces);
    assert_eq!(actual.edges, expected.edges);
    assert_eq!(actual.game_attributes, expected.game_attributes);
    for (v, p) in &actual.vertices {
        for (a, b) in p.iter().zip(expected.vertices[v]) {
            assert!((a - b).abs() < 2e-6);
        }
    }
    let copies = &planned.output_roles["copies"];
    let min_height = copies
        .iter()
        .flat_map(|f| actual.faces[f].vertices.iter())
        .map(|v| {
            (0..3)
                .map(|i| (f64::from(actual.vertices[v][i]) - hit.point[i]) * hit.normal[i])
                .sum::<f64>()
        })
        .fold(f64::INFINITY, f64::min);
    assert!((min_height - 0.03).abs() < 2e-6);
    validate(&actual).unwrap();
}
