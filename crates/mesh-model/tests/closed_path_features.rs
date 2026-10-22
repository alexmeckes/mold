use mesh_model::*;
use std::collections::{BTreeMap, BTreeSet};

fn body() -> PolyMesh {
    evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box {
                size: [10., 8., 4.],
            }),
        )
        .unwrap(),
    )
    .unwrap()
}
fn top(m: &PolyMesh) -> FaceId {
    select_normal(m, [0., 0., 1.], 0.999).unwrap()[0]
}
fn params(rib: bool) -> closed_path_feature::Params {
    closed_path_feature::Params {
        anchor: [0., 0., 2.],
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
    }
}
fn operation(face: FaceId, params: closed_path_feature::Params) -> Operation {
    Operation::ClosedPathFeature { face, params }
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
fn area(m: &PolyMesh, face: FaceId) -> f64 {
    let mut only = m.clone();
    only.faces.retain(|&id, _| id == face);
    only.edges.clear();
    let t = triangulate(&only).unwrap();
    t.mesh
        .triangles
        .iter()
        .map(|tri| {
            let [a, b, c] = tri.map(|i| t.mesh.positions[i as usize].map(f64::from));
            let u: [f64; 3] = std::array::from_fn(|k| b[k] - a[k]);
            let v: [f64; 3] = std::array::from_fn(|k| c[k] - a[k]);
            ((u[1] * v[2] - u[2] * v[1]).powi(2)
                + (u[2] * v[0] - u[0] * v[2]).powi(2)
                + (u[0] * v[1] - u[1] * v[0]).powi(2))
            .sqrt()
                / 2.
        })
        .sum()
}
fn closed_connected(m: &PolyMesh) {
    validate(m).unwrap();
    let mut incidence = BTreeMap::new();
    let mut adjacency = BTreeMap::<FaceId, BTreeSet<FaceId>>::new();
    for (&id, f) in &m.faces {
        for (i, j) in f.boundary_corner_pairs().unwrap() {
            let a = f.vertices[i];
            let b = f.vertices[j];
            let mut pair = [a, b];
            pair.sort();
            incidence
                .entry(pair)
                .or_insert(Vec::new())
                .push((id, a < b));
        }
    }
    for pair in incidence.values() {
        assert_eq!(pair.len(), 2);
        assert_ne!(pair[0].1, pair[1].1);
        adjacency.entry(pair[0].0).or_default().insert(pair[1].0);
        adjacency.entry(pair[1].0).or_default().insert(pair[0].0);
    }
    let mut unseen = m.faces.keys().copied().collect::<BTreeSet<_>>();
    let mut pending = vec![unseen.pop_first().unwrap()];
    while let Some(id) = pending.pop() {
        for other in &adjacency[&id] {
            if unseen.remove(other) {
                pending.push(*other);
            }
        }
    }
    assert!(
        unseen.is_empty(),
        "island must remain integrated into the original solid"
    );
}
fn pocket(m: &PolyMesh, face: FaceId, center: [f32; 2], size: [f32; 2], name: &str) -> PolyMesh {
    evaluate_reference(
        &plan(
            m,
            &Operation::ProfilePocket {
                face,
                params: profile_pocket::Params {
                    anchor: [0., 0., 2.],
                    tangent: [1., 0., 0.],
                    profile: ProfileShape::Rectangle { center, size },
                    termination: profile_pocket::Termination::Blind { depth: 0.25 },
                    name: name.into(),
                },
            },
        )
        .unwrap(),
    )
    .unwrap()
}

#[test]
fn cyclic_miters_preserve_analytical_annulus_island_volume_winding_and_roles() {
    let m = body();
    let face = top(&m);
    for rib in [false, true] {
        for reverse in [false, true] {
            let mut p = params(rib);
            if reverse {
                p.path.reverse();
            }
            let plan = plan(&m, &operation(face, p)).unwrap();
            let out = evaluate_reference(&plan).unwrap();
            closed_connected(&out);
            assert!((volume(&out) - (320. + 6. * if rib { 0.75 } else { -0.5 })).abs() < 1e-6);
            let cap = plan.output_roles[if rib { "cap" } else { "floor" }][0];
            let island = plan.output_roles["island"][0];
            assert!((area(&out, cap) - 6.).abs() < 1e-6);
            assert!((area(&out, island) - 5.25).abs() < 1e-6);
            assert!((area(&out, face) - 68.75).abs() < 1e-6);
            assert_eq!(out.faces[&cap].hole_names, ["channel"]);
            assert_eq!(plan.output_roles["walls"].len(), 8);
            assert_eq!(plan.output_roles["outer_walls"].len(), 4);
            assert_eq!(plan.output_roles["inner_walls"].len(), 4);
            assert!(plan.output_roles[if rib { "floor" } else { "cap" }].is_empty());
            for (role, x, y) in [("outer_rim", 2.25, 1.25), ("inner_rim", 1.75, 0.75)] {
                assert_eq!(plan.vertex_roles[role].len(), 4);
                assert_eq!(plan.edge_roles[role].len(), 4);
                for &v in &plan.vertex_roles[role] {
                    let p = out.vertices[&v];
                    assert_eq!(p[0].abs(), x);
                    assert_eq!(p[1].abs(), y);
                    assert_eq!(p[2], 2.);
                }
            }
            for v in &out.faces[&island].vertices {
                assert_eq!(out.vertices[v][2], 2.);
            }
        }
    }
}

#[test]
fn concave_sampled_and_tilted_loops_have_independent_perimeter_volume() {
    let m = body();
    let face = top(&m);
    let paths = [
        vec![
            [-2., -1.],
            [2., -1.],
            [2., 1.],
            [0., 1.],
            [0., 0.],
            [-2., 0.],
        ],
        (0..32)
            .map(|i| {
                let t = i as f32 * std::f32::consts::TAU / 32.;
                [2. * t.cos(), 2. * t.sin()]
            })
            .collect(),
    ];
    for path in paths {
        for rib in [false, true] {
            for tilted in [false, true] {
                let mut source = m.clone();
                let mut p = params(rib);
                p.path = path.clone();
                p.width = 0.25;
                if tilted {
                    for v in source.vertices.values_mut() {
                        let [x, y, z] = *v;
                        *v = [x, -z, y];
                    }
                    p.anchor = [0., -2., 0.];
                }
                let perimeter: f64 = (0..path.len())
                    .map(|i| {
                        let a = path[i];
                        let b = path[(i + 1) % path.len()];
                        ((f64::from(a[0]) - f64::from(b[0])).powi(2)
                            + (f64::from(a[1]) - f64::from(b[1])).powi(2))
                        .sqrt()
                    })
                    .sum();
                let plan = plan(&source, &operation(face, p)).unwrap();
                let out = evaluate_reference(&plan).unwrap();
                closed_connected(&out);
                assert!(
                    (volume(&out) - (320. + perimeter * 0.25 * if rib { 0.75 } else { -0.5 }))
                        .abs()
                        < 1e-5
                );
                assert_eq!(plan.output_roles["walls"].len(), 2 * path.len());
            }
        }
    }
}

#[test]
fn central_and_remote_old_holes_retain_ids_attributes_and_geometry() {
    let mut m = body();
    let face = top(&m);
    m.faces.get_mut(&face).unwrap().material = 17;
    m.faces.get_mut(&face).unwrap().shading = FaceShading::Smooth;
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
    m = pocket(&m, face, [0., 0.], [1., 0.5], "inner_vent");
    m = pocket(&m, face, [3.5, 0.], [0.5, 0.5], "remote");
    let source = m.faces[&face].clone();
    let ranges = source.ring_ranges().unwrap();
    for rib in [false, true] {
        let p = plan(&m, &operation(face, params(rib))).unwrap();
        let out = evaluate_reference(&p).unwrap();
        closed_connected(&out);
        assert!((volume(&out) - (319.8125 + if rib { 4.5 } else { -3. })).abs() < 1e-6);
        let island = p.output_roles["island"][0];
        let cap = p.output_roles[if rib { "cap" } else { "floor" }][0];
        assert_eq!(out.faces[&island].hole_names, ["inner_vent"]);
        assert_eq!(out.faces[&face].hole_names, ["remote", "channel"]);
        for (&id, v) in &m.vertices {
            assert_eq!(out.vertices[&id], *v);
        }
        for (&id, f) in &m.faces {
            if id != face {
                assert_eq!(out.faces[&id], *f);
            }
        }
        for (&id, e) in &m.edges {
            assert_eq!(out.edges[&id], *e);
        }
        for (dest, old_range) in [(island, ranges[1].clone()), (face, ranges[2].clone())] {
            let f = &out.faces[&dest];
            let r = f.ring_ranges().unwrap()[1].clone();
            assert_eq!(&f.vertices[r.clone()], &source.vertices[old_range.clone()]);
            assert_eq!(
                &f.corner_uvs[r.clone()],
                &source.corner_uvs[old_range.clone()]
            );
            assert_eq!(
                &out.game_attributes.uv1[&dest][r.clone()],
                &m.game_attributes.uv1[&face][old_range.clone()]
            );
            assert_eq!(
                &out.game_attributes.colors[&dest][r],
                &m.game_attributes.colors[&face][old_range]
            );
        }
        for id in [island, cap] {
            let f = &out.faces[&id];
            assert_eq!(f.material, 17);
            assert_eq!(f.shading, FaceShading::Smooth);
            for (i, v) in f.vertices.iter().enumerate() {
                let [x, y, _] = out.vertices[v];
                for (actual, expected) in out.game_attributes.uv1[&id][i]
                    .into_iter()
                    .zip([x + 2. * y, y])
                {
                    assert!((actual - expected).abs() < 2e-6);
                }
                for (actual, expected) in out.game_attributes.colors[&id][i].into_iter().zip([
                    x / 10. + 0.5,
                    y / 8. + 0.5,
                    0.25,
                    1.,
                ]) {
                    assert!((actual - expected).abs() < 2e-6);
                }
            }
        }
        for id in &p.output_roles["walls"] {
            assert_eq!(out.faces[id].shading, FaceShading::Flat);
            assert_eq!(out.game_attributes.uv1[id], out.faces[id].corner_uvs);
            assert_eq!(p.provenance[id], [face]);
        }
    }
}

#[test]
fn island_accepts_followup_features_and_original_holes_may_be_through_openings() {
    let m = body();
    let face = top(&m);
    let exit = select_normal(&m, [0., 0., -1.], 0.999).unwrap()[0];
    let m = evaluate_reference(
        &plan(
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
                    termination: profile_pocket::Termination::Through { exit_face: exit },
                    name: "vent".into(),
                },
            },
        )
        .unwrap(),
    )
    .unwrap();
    for rib in [false, true] {
        let p = plan(&m, &operation(face, params(rib))).unwrap();
        let out = evaluate_reference(&p).unwrap();
        closed_connected(&out);
        let island = p.output_roles["island"][0];
        let final_mesh = pocket(&out, island, [0., 0.5], [1., 0.25], "new_vent");
        closed_connected(&final_mesh);
        assert!((volume(&final_mesh) - (318. + if rib { 4.5 } else { -3. } - 0.0625)).abs() < 1e-6);
    }
}

#[test]
fn invalid_loops_widths_frames_names_depths_charts_and_contacts_reject_without_mutation() {
    let m = body();
    let face = top(&m);
    let saved = m.clone();
    for rib in [false, true] {
        for path in [
            vec![],
            vec![[0., 0.], [1., 0.]],
            vec![[0., 0.]; 33],
            vec![[0., 0.], [1., 0.], [0., 0.]],
            vec![[-1., -1.], [1., 1.], [-1., 1.], [1., -1.]],
            vec![[0., 0.], [1., 0.], [1., 1.], [0., 0.]],
            vec![[0., 0.], [2., 0.], [0.1, 0.01]],
            vec![[0., 0.], [f32::NAN, 1.], [1., 0.]],
            vec![[-2., -1.], [2., -1.], [2., -0.9], [-2., -0.9]],
        ] {
            let mut p = params(rib);
            p.path = path.clone();
            assert!(plan(&m, &operation(face, p)).is_err(), "accepted {path:?}");
            assert_eq!(m, saved);
        }
        for width in [0., -1., 1e-9, 2., 10., f32::NAN, f32::INFINITY] {
            let mut p = params(rib);
            p.width = width;
            assert!(plan(&m, &operation(face, p)).is_err(), "accepted {width}");
        }
        for tangent in [[0., 0., 0.], [0., 0., 1.], [f32::NAN, 0., 0.]] {
            let mut p = params(rib);
            p.tangent = tangent;
            assert!(plan(&m, &operation(face, p)).is_err());
        }
        for name in ["", "has space"] {
            let mut p = params(rib);
            p.name = name.into();
            assert!(plan(&m, &operation(face, p)).is_err());
        }
    }
    for feature in [
        path_feature::Feature::Groove { depth: 4. },
        path_feature::Feature::Groove { depth: 5. },
        path_feature::Feature::Groove { depth: 0. },
        path_feature::Feature::Rib { height: 1e-9 },
        path_feature::Feature::Rib { height: -1. },
        path_feature::Feature::Rib {
            height: f32::INFINITY,
        },
        path_feature::Feature::Groove { depth: f32::NAN },
    ] {
        let mut p = params(false);
        p.feature = feature;
        assert!(plan(&m, &operation(face, p)).is_err());
    }
    let mut nonaffine = m.clone();
    nonaffine.faces.get_mut(&face).unwrap().corner_uvs[0][0] += 0.1;
    assert!(plan(&nonaffine, &operation(face, params(false))).is_err());
    for (center, size) in [
        ([2., 0.], [0.25, 0.25]),
        ([1.5, 0.], [0.5, 0.25]),
        ([2.5, 0.], [0.5, 0.25]),
        ([0., 0.], [5., 3.]),
        ([0., 1.], [1., 1.]),
    ] {
        let source = pocket(&m, face, center, size, "old");
        let before = source.clone();
        for rib in [false, true] {
            assert!(
                plan(&source, &operation(face, params(rib))).is_err(),
                "accepted contact/crossing {center:?}/{size:?}"
            );
            assert_eq!(source, before);
        }
    }
}

#[test]
fn sixteen_source_holes_move_to_island_without_consuming_an_extra_island_hole() {
    let mut m = body();
    let face = top(&m);
    for y in 0..4 {
        for x in 0..4 {
            m = pocket(
                &m,
                face,
                [-1.2 + x as f32 * 0.8, -0.45 + y as f32 * 0.3],
                [0.2, 0.1],
                &format!("vent_{x}_{y}"),
            );
        }
    }
    assert_eq!(m.faces[&face].hole_names.len(), 16);
    let before = volume(&m);
    for rib in [false, true] {
        let p = plan(&m, &operation(face, params(rib))).unwrap();
        let out = evaluate_reference(&p).unwrap();
        closed_connected(&out);
        assert_eq!(
            out.faces[&p.output_roles["island"][0]].hole_names,
            m.faces[&face].hole_names
        );
        assert_eq!(out.faces[&face].hole_names, ["channel"]);
        assert!((volume(&out) - (before + if rib { 4.5 } else { -3. })).abs() < 1e-6);
    }
}
