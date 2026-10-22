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
fn actual_gpu_builds_closed_annuli_with_retained_island_vents_and_affine_fields() {
    let ctx = GpuContext::new().unwrap();
    eprintln!("actual adapter: {:?}", ctx.adapter_info());
    let gpu = GpuModelExecutor::new(&ctx).unwrap();
    let initial = plan(
        &PolyMesh::default(),
        &Operation::Primitive(Primitive::Box {
            size: [10., 8., 4.],
        }),
    )
    .unwrap();
    let mut m = gpu.execute(&ctx, &initial).unwrap();
    let face = select_normal(&m, [0., 0., 1.], 0.999).unwrap()[0];
    m.faces.get_mut(&face).unwrap().material = 13;
    let positions = m.faces[&face]
        .vertices
        .iter()
        .map(|v| m.vertices[v])
        .collect::<Vec<_>>();
    m.game_attributes.uv1.insert(
        face,
        positions.iter().map(|p| [p[0] + 2. * p[1], p[1]]).collect(),
    );
    m.game_attributes.colors.insert(
        face,
        positions
            .iter()
            .map(|p| [p[0] / 10. + 0.5, p[1] / 8. + 0.5, 0.25, 1.])
            .collect(),
    );
    let vent = plan(
        &m,
        &Operation::ProfilePocket {
            face,
            params: profile_pocket::Params {
                anchor: [0., 0., 2.],
                tangent: [1., 0., 0.],
                profile: ProfileShape::Rectangle {
                    center: [0., 0.],
                    size: [1., 0.5],
                },
                termination: profile_pocket::Termination::Blind { depth: 0.25 },
                name: "vent".into(),
            },
        },
    )
    .unwrap();
    let m = gpu.execute(&ctx, &vent).unwrap();
    assert_eq!(m, evaluate_reference(&vent).unwrap());
    for rib in [false, true] {
        for tilted in [false, true] {
            let mut source = m.clone();
            let anchor = if tilted {
                for v in source.vertices.values_mut() {
                    let [x, y, z] = *v;
                    *v = [x, -z, y];
                }
                [0., -2., 0.]
            } else {
                [0., 0., 2.]
            };
            let p = plan(
                &source,
                &Operation::ClosedPathFeature {
                    face,
                    params: closed_path_feature::Params {
                        anchor,
                        tangent: [1., 0., 0.],
                        path: vec![[-2., -1.], [2., -1.], [2., 1.], [-2., 1.]],
                        width: 0.5,
                        corner: closed_path_feature::CornerStyle::Miter,
                        feature: if rib {
                            path_feature::Feature::Rib { height: 0.75 }
                        } else {
                            path_feature::Feature::Groove { depth: 0.5 }
                        },
                        name: "channel".into(),
                    },
                },
            )
            .unwrap();
            let actual = gpu.execute(&ctx, &p).unwrap();
            assert_eq!(actual, evaluate_reference(&p).unwrap());
            validate(&actual).unwrap();
            assert!((volume(&actual) - (319.875 + if rib { 4.5 } else { -3. })).abs() < 1e-6);
            let island = p.output_roles["island"][0];
            let cap = p.output_roles[if rib { "cap" } else { "floor" }][0];
            assert_eq!(actual.faces[&island].hole_names, ["vent"]);
            assert_eq!(actual.faces[&cap].hole_names, ["channel"]);
            assert_eq!(p.output_roles["walls"].len(), 8);
            for id in [island, cap] {
                assert_eq!(actual.faces[&id].material, 13);
                assert!(actual.game_attributes.uv1.contains_key(&id));
                assert!(actual.game_attributes.colors.contains_key(&id));
            }
            for v in &p.vertex_roles["inner_rim"] {
                assert_eq!(
                    actual.vertices[v][if tilted { 1 } else { 2 }],
                    if tilted { -2. } else { 2. }
                );
            }
        }
    }
}
