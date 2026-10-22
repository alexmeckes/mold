use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
use mesh_model::*;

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
fn actual_gpu_builds_both_path_modes_with_corner_geometry_and_attributed_recipes() {
    let ctx = GpuContext::new().unwrap();
    eprintln!("actual adapter: {:?}", ctx.adapter_info());
    let gpu = GpuModelExecutor::new(&ctx).unwrap();
    let initial = plan(
        &PolyMesh::default(),
        &Operation::Primitive(Primitive::Box { size: [8., 6., 4.] }),
    )
    .unwrap();
    let mut m = gpu.execute(&ctx, &initial).unwrap();
    let top = select_normal(&m, [0., 0., 1.], 0.999).unwrap()[0];
    m.faces.get_mut(&top).unwrap().material = 5;
    let points = m.faces[&top]
        .vertices
        .iter()
        .map(|v| m.vertices[v])
        .collect::<Vec<_>>();
    m.game_attributes
        .uv1
        .insert(top, points.iter().map(|p| [p[0] + p[1], p[1]]).collect());
    m.game_attributes.colors.insert(
        top,
        points
            .iter()
            .map(|p| [p[0] / 8. + 0.5, p[1] / 6. + 0.5, 0.25, 1.])
            .collect(),
    );
    for (feature, role, amount) in [
        (path_feature::Feature::Groove { depth: 0.5 }, "floor", -0.5),
        (path_feature::Feature::Rib { height: 0.75 }, "cap", 0.75),
    ] {
        for rotated in [false, true] {
            let mut source = m.clone();
            let anchor = if rotated {
                for p in source.vertices.values_mut() {
                    let [x, y, z] = *p;
                    *p = [x, -z, y];
                }
                [0., -2., 0.]
            } else {
                [0., 0., 2.]
            };
            let operation = Operation::PathFeature {
                face: top,
                params: path_feature::Params {
                    anchor,
                    tangent: [1., 0., 0.],
                    path: vec![[-2., -1.], [1., -1.], [1., 1.]],
                    width: 0.5,
                    feature: feature.clone(),
                    name: "line".into(),
                },
            };
            let plan = plan(&source, &operation).unwrap();
            let expected = evaluate_reference(&plan).unwrap();
            let actual = gpu.execute(&ctx, &plan).unwrap();
            assert_eq!(actual, expected);
            validate(&actual).unwrap();
            assert!((volume(&actual) - (192. + 2.5 * amount)).abs() < 1e-6);
            assert_eq!(plan.output_roles[role].len(), 1);
            assert_eq!(plan.output_roles["walls"].len(), 6);
            for vertex in &plan.vertex_roles["rim"] {
                let p = actual.vertices[vertex];
                assert!(if rotated { p[1] == -2. } else { p[2] == 2. });
            }
            let cap = plan.output_roles[role][0];
            assert_eq!(actual.faces[&cap].material, 5);
            assert!(actual.game_attributes.uv1.contains_key(&cap));
            assert!(actual.game_attributes.colors.contains_key(&cap));
        }
    }
}
