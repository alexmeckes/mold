use mesh_model::*;
use std::collections::{BTreeMap, BTreeSet};

fn body() -> PolyMesh {
    evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box { size: [8., 6., 4.] }),
        )
        .unwrap(),
    )
    .unwrap()
}
fn top(m: &PolyMesh) -> FaceId {
    select_normal(m, [0., 0., 1.], 0.999).unwrap()[0]
}
fn params(feature: path_feature::Feature) -> path_feature::Params {
    path_feature::Params {
        anchor: [0., 0., 2.],
        tangent: [1., 0., 0.],
        path: vec![[-2., -1.], [1., -1.], [1., 1.]],
        width: 0.5,
        feature,
        name: "panel_line".into(),
    }
}
fn operation(m: &PolyMesh, params: path_feature::Params) -> Operation {
    Operation::PathFeature {
        face: top(m),
        params,
    }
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
fn closed(m: &PolyMesh) {
    validate(m).unwrap();
    let mut incidence = BTreeMap::new();
    for f in m.faces.values() {
        for (i, j) in f.boundary_corner_pairs().unwrap() {
            let a = f.vertices[i];
            let b = f.vertices[j];
            let mut pair = [a, b];
            pair.sort();
            incidence.entry(pair).or_insert(Vec::new()).push(a < b);
        }
    }
    assert!(incidence.values().all(|v| v.len() == 2 && v[0] != v[1]));
}
fn features() -> [(path_feature::Feature, &'static str, f64); 2] {
    [
        (path_feature::Feature::Groove { depth: 0.5 }, "floor", -0.5),
        (path_feature::Feature::Rib { height: 0.75 }, "cap", 0.75),
    ]
}

#[test]
fn straight_and_corner_paths_have_independent_width_endpoints_and_volume() {
    let m = body();
    for (feature, cap, displacement) in features() {
        for (path, expected, length) in [
            (
                vec![[-2., 0.], [2., 0.]],
                vec![[-2., -0.25], [2., -0.25], [2., 0.25], [-2., 0.25]],
                4.,
            ),
            (
                vec![[-2., -1.], [1., -1.], [1., 1.]],
                vec![
                    [-2., -1.25],
                    [1.25, -1.25],
                    [1.25, 1.],
                    [0.75, 1.],
                    [0.75, -0.75],
                    [-2., -0.75],
                ],
                5.,
            ),
        ] {
            for reverse in [false, true] {
                let mut p = params(feature.clone());
                p.path = path.clone();
                if reverse {
                    p.path.reverse();
                }
                let p = plan(&m, &operation(&m, p)).unwrap();
                let out = evaluate_reference(&p).unwrap();
                closed(&out);
                assert!((volume(&out) - (192. + length * 0.5 * displacement)).abs() < 1e-6);
                let rim = &p.vertex_roles["rim"];
                assert_eq!(rim.len(), expected.len());
                for expected in &expected {
                    assert!(
                        rim.iter()
                            .any(|v| out.vertices[v] == [expected[0], expected[1], 2.])
                    );
                }
                assert_eq!(p.output_roles[cap].len(), 1);
                assert_eq!(p.output_roles["walls"].len(), expected.len());
                assert_eq!(p.edge_roles["rim"].len(), expected.len());
                for v in &out.faces[&p.output_roles[cap][0]].vertices {
                    assert_eq!(f64::from(out.vertices[v][2]), 2. + displacement);
                }
            }
        }
    }
}

#[test]
fn oblique_miter_and_tilted_face_have_analytical_volume_and_bounded_corner() {
    let m = body();
    for (feature, _, displacement) in features() {
        let mut p = params(feature);
        p.path = vec![[-2., 0.], [0., 0.], [1.5, 2.]];
        let first = plan(&m, &operation(&m, p.clone())).unwrap();
        let out = evaluate_reference(&first).unwrap();
        closed(&out);
        assert!((volume(&out) - (192. + 4.5 * 0.5 * displacement)).abs() < 3e-6);
        for expected in [[0.125, -0.25, 2.], [-0.125, 0.25, 2.]] {
            assert!(
                first.vertex_roles["rim"]
                    .iter()
                    .any(|v| out.vertices[v] == expected)
            );
        }
        let mut tilted = m.clone();
        for point in tilted.vertices.values_mut() {
            let [x, y, z] = *point;
            *point = [x, -z, y];
        }
        p.anchor = [0., -2., 0.];
        let plan = plan(
            &tilted,
            &Operation::PathFeature {
                face: top(&m),
                params: p,
            },
        )
        .unwrap();
        let out = evaluate_reference(&plan).unwrap();
        closed(&out);
        assert!((volume(&out) - (192. + 4.5 * 0.5 * displacement)).abs() < 3e-6);
    }
}

#[test]
fn affine_fields_original_geometry_and_policies_survive_both_features() {
    let mut m = body();
    let face = top(&m);
    m.faces.get_mut(&face).unwrap().material = 17;
    m.faces.get_mut(&face).unwrap().shading = FaceShading::Smooth;
    let points = m.faces[&face]
        .vertices
        .iter()
        .map(|v| m.vertices[v])
        .collect::<Vec<_>>();
    m.game_attributes.uv1.insert(
        face,
        points.iter().map(|p| [p[0] + 2. * p[1], p[1]]).collect(),
    );
    m.game_attributes.colors.insert(
        face,
        points
            .iter()
            .map(|p| [p[0] / 8. + 0.5, p[1] / 6. + 0.5, 0.25, 1.])
            .collect(),
    );
    for edge in m.edges.values_mut() {
        edge.seam = true;
        edge.crease = 0.375;
    }
    for (feature, cap_role, _) in features() {
        let p = plan(&m, &operation(&m, params(feature))).unwrap();
        let out = evaluate_reference(&p).unwrap();
        closed(&out);
        for (id, vertex) in &m.vertices {
            assert_eq!(out.vertices[id], *vertex);
        }
        for (id, old_face) in &m.faces {
            if *id != face {
                assert_eq!(out.faces[id], *old_face);
            }
        }
        for (id, edge) in &m.edges {
            assert_eq!(out.edges[id], *edge);
        }
        assert_eq!(
            &out.faces[&face].corner_uvs[..4],
            &m.faces[&face].corner_uvs
        );
        assert_eq!(
            &out.game_attributes.uv1[&face][..4],
            &m.game_attributes.uv1[&face]
        );
        assert_eq!(
            &out.game_attributes.colors[&face][..4],
            &m.game_attributes.colors[&face]
        );
        let cap = p.output_roles[cap_role][0];
        assert_eq!(out.faces[&cap].material, 17);
        assert_eq!(out.faces[&cap].shading, FaceShading::Smooth);
        for (i, v) in out.faces[&cap].vertices.iter().enumerate() {
            let [x, y, _] = out.vertices[v];
            for (a, b) in out.game_attributes.uv1[&cap][i]
                .into_iter()
                .zip([x + 2. * y, y])
            {
                assert!((a - b).abs() < 1e-6);
            }
            for (a, b) in out.game_attributes.colors[&cap][i].into_iter().zip([
                x / 8. + 0.5,
                y / 6. + 0.5,
                0.25,
                1.,
            ]) {
                assert!((a - b).abs() < 1e-6);
            }
        }
        let generated = p.vertex_roles["rim"]
            .iter()
            .copied()
            .chain(p.vertex_roles[cap_role].iter().copied())
            .collect::<BTreeSet<_>>();
        for edge in out
            .edges
            .values()
            .filter(|e| e.vertices.iter().all(|v| generated.contains(v)))
        {
            assert!(edge.seam);
            assert_eq!(edge.crease, 1.);
        }
        for wall in &p.output_roles["walls"] {
            assert_eq!(p.provenance[wall], vec![face]);
            assert_eq!(out.faces[wall].material, 17);
            assert_eq!(out.faces[wall].shading, FaceShading::Flat);
            assert_eq!(out.game_attributes.uv1[wall], out.faces[wall].corner_uvs);
        }
    }
}

#[test]
fn maximum_point_budget_preserves_collinear_samples_and_analytical_volume() {
    let m = body();
    for (feature, cap, displacement) in features() {
        let mut p = params(feature);
        p.path = (0..32).map(|i| [-2. + i as f32 * 0.125, 0.]).collect();
        p.width = 0.25;
        let p = plan(&m, &operation(&m, p)).unwrap();
        let out = evaluate_reference(&p).unwrap();
        closed(&out);
        assert_eq!(p.output_roles["walls"].len(), 64);
        assert_eq!(p.vertex_roles[cap].len(), 64);
        assert!((volume(&out) - (192. + 3.875 * 0.25 * displacement)).abs() < 1e-6);
    }
}

#[test]
fn crossing_contact_reversal_collapse_miter_budget_and_precision_reject_without_mutation() {
    let m = body();
    let saved = m.clone();
    let paths = [
        vec![],
        vec![[0., 0.]],
        vec![[0., 0.]; 33],
        vec![[0., 0.], [0., 0.]],
        vec![[0., 0.], [1., 0.], [0., 0.]],
        vec![[-1., -1.], [1., 1.], [-1., 1.], [1., -1.]],
        vec![[0., 0.], [1., 0.], [1., 1.], [0., 0.]],
        vec![[-2., 0.], [0., 0.], [-1., 0.01]],
        vec![[-1., 0.], [0., 0.], [0., 0.1], [-1., 0.1]],
        vec![[-2., 0.], [2., 0.], [2., 0.25], [-2., 0.25]],
        vec![[0., 0.], [f32::NAN, 1.]],
        vec![[0., 2.75], [1., 2.75]],
        vec![[0., 3.], [1., 3.]],
    ];
    for (feature, _, _) in features() {
        for path in &paths {
            let mut p = params(feature.clone());
            p.path = path.clone();
            assert!(plan(&m, &operation(&m, p)).is_err(), "accepted {path:?}");
            assert_eq!(m, saved);
        }
        for width in [0., -1., f32::NAN, f32::INFINITY, 1e-9, 10.] {
            let mut p = params(feature.clone());
            p.width = width;
            assert!(
                plan(&m, &operation(&m, p)).is_err(),
                "accepted width {width}"
            );
            assert_eq!(m, saved);
        }
    }
    let mut p = params(path_feature::Feature::Groove { depth: 4. });
    assert!(plan(&m, &operation(&m, p.clone())).is_err());
    p.feature = path_feature::Feature::Rib { height: 1e-9 };
    assert!(plan(&m, &operation(&m, p)).is_err());
}

#[test]
fn repeated_features_reject_contact_and_allow_disjoint_named_strips() {
    let m = body();
    let first = plan(
        &m,
        &operation(&m, params(path_feature::Feature::Groove { depth: 0.5 })),
    )
    .unwrap();
    let first = evaluate_reference(&first).unwrap();
    let saved = first.clone();
    for y in [-1., -0.5] {
        let mut p = params(path_feature::Feature::Rib { height: 0.5 });
        p.name = "intersecting_rib".into();
        p.path = vec![[-2., y], [0., y]];
        assert!(plan(&first, &operation(&first, p)).is_err());
        assert_eq!(first, saved);
    }
    let mut p = params(path_feature::Feature::Rib { height: 0.5 });
    p.name = "separate_rib".into();
    p.path = vec![[-2., 1.], [0., 1.]];
    let out = evaluate_reference(&plan(&first, &operation(&first, p)).unwrap()).unwrap();
    closed(&out);
    assert!((volume(&out) - (192. - 2.5 * 0.5 + 1. * 0.5)).abs() < 1e-6);
    assert_eq!(
        out.faces[&top(&m)].hole_names,
        ["panel_line", "separate_rib"]
    );
}
