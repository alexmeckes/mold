use mesh_model::*;

fn eval(m: &PolyMesh, op: Operation) -> PolyMesh {
    evaluate_reference(&plan(m, &op).unwrap()).unwrap()
}
fn cube() -> PolyMesh {
    eval(
        &PolyMesh::default(),
        Operation::Primitive(Primitive::Box { size: [2.; 3] }),
    )
}
fn top(m: &PolyMesh) -> Vec<FaceId> {
    select_normal(m, [0., 0., 1.], 0.999).unwrap()
}
fn author(m: &mut PolyMesh) {
    for (&id, f) in &mut m.faces {
        // Per-face charts deliberately differ on the selected boundary.
        f.corner_uvs = f
            .vertices
            .iter()
            .map(|v| {
                let p = m.vertices[v];
                [id.0 as f32 + p[0], 2. * p[1] + p[2]]
            })
            .collect();
        m.game_attributes.uv1.insert(
            id,
            f.corner_uvs
                .iter()
                .map(|u| [u[0] * 3., u[1] * 2.])
                .collect(),
        );
        m.game_attributes.colors.insert(
            id,
            f.vertices
                .iter()
                .map(|v| {
                    let p = m.vertices[v];
                    [0.3 + p[0] * 0.01, 0.4 + p[1] * 0.01, 0.5 + p[2] * 0.01, 0.9]
                })
                .collect(),
        );
    }
    for e in m.edges.values_mut() {
        e.crease = 0.6;
    }
}
fn operation(faces: Vec<FaceId>, inset: bool, policy: RegionAttributePolicy) -> Operation {
    if inset {
        Operation::InsetRegion {
            faces,
            distance: 0.25,
            attribute_policy: policy,
        }
    } else {
        Operation::ExtrudeRegion {
            faces,
            distance: 0.5,
            attribute_policy: policy,
        }
    }
}
fn pair(mut p: [VertexId; 2]) -> [VertexId; 2] {
    p.sort();
    p
}
#[test]
fn cap_samples_wall_charts_endpoint_colors_and_remote_attributes_have_independent_expectations() {
    for inset in [true, false] {
        let mut m = cube();
        author(&mut m);
        let selected = top(&m)[0];
        let sf = &m.faces[&selected];
        let before = m.clone();
        let p = plan(
            &m,
            &operation(
                vec![selected],
                inset,
                RegionAttributePolicy::GeneratedCharts,
            ),
        )
        .unwrap();
        let out = evaluate_reference(&p).unwrap();
        validate(&out).unwrap();
        assert_eq!(m, before);
        let cap = p.output_roles["cap"][0];
        let cf = &out.faces[&cap];
        let cap_source = cf
            .vertices
            .iter()
            .map(|v| {
                let q = out.vertices[v];
                sf.vertices
                    .iter()
                    .position(|v| {
                        let old = m.vertices[v];
                        let expected = if inset {
                            [old[0] * 0.75, old[1] * 0.75, 1.]
                        } else {
                            [old[0], old[1], 1.5]
                        };
                        q == expected
                    })
                    .unwrap()
            })
            .collect::<Vec<_>>();
        for (k, &i) in cap_source.iter().enumerate() {
            assert_eq!(cf.corner_uvs[k], sf.corner_uvs[i]);
            assert_eq!(
                out.game_attributes.uv1[&cap][k],
                m.game_attributes.uv1[&selected][i]
            );
            assert_eq!(
                out.game_attributes.colors[&cap][k],
                m.game_attributes.colors[&selected][i]
            );
        }
        assert_eq!(p.output_roles["sides"].len(), 4);
        for id in &p.output_roles["sides"] {
            let f = &out.faces[id];
            assert_eq!(p.provenance[id], vec![selected]);
            assert_eq!(f.material, sf.material);
            assert_eq!(f.shading, sf.shading);
            assert_eq!(f.corner_uvs, [[0., 0.], [1., 0.], [1., 1.], [0., 1.]]);
            assert_eq!(out.game_attributes.uv1[id], f.corner_uvs);
            let a = sf
                .vertices
                .iter()
                .position(|v| *v == f.vertices[0])
                .unwrap();
            let b = sf
                .vertices
                .iter()
                .position(|v| *v == f.vertices[1])
                .unwrap();
            let colors = &m.game_attributes.colors[&selected];
            assert_eq!(
                out.game_attributes.colors[id],
                [colors[a], colors[b], colors[b], colors[a]]
            );
            for (i, j) in f.boundary_corner_pairs().unwrap() {
                assert!(
                    out.edges
                        .values()
                        .find(|e| pair(e.vertices) == pair([f.vertices[i], f.vertices[j]]))
                        .unwrap()
                        .seam
                );
            }
        }
        for (&id, f) in &m.faces {
            if id != selected {
                assert_eq!(out.faces[&id], *f);
                assert_eq!(out.game_attributes.uv1[&id], m.game_attributes.uv1[&id]);
                assert_eq!(
                    out.game_attributes.colors[&id],
                    m.game_attributes.colors[&id]
                );
            }
        }
        for (a, b) in cf.boundary_corner_pairs().unwrap() {
            let e = out
                .edges
                .values()
                .find(|e| pair(e.vertices) == pair([cf.vertices[a], cf.vertices[b]]))
                .unwrap();
            assert_eq!(e.crease, 0.6);
            assert!(e.seam);
        }
        for (&id, e) in &m.edges {
            // Surviving source edges retain creases; remote ones retain seams too.
            if let Some(new) = out.edges.get(&id) {
                assert_eq!(new.crease, e.crease);
                if !e.vertices.iter().all(|v| sf.vertices.contains(v)) {
                    assert_eq!(new, e);
                }
            }
        }
    }
}
fn split() -> PolyMesh {
    let m = cube();
    let f = top(&m)[0];
    let v = &m.faces[&f].vertices;
    eval(
        &m,
        Operation::FaceSplit {
            face: f,
            a: v[0],
            b: v[2],
        },
    )
}
#[test]
fn extrusion_keeps_internal_charts_and_protected_edges_while_inset_rejects_ambiguous_merges() {
    let mut m = split();
    author(&mut m);
    let faces = top(&m);
    let common = m.faces[&faces[0]]
        .vertices
        .iter()
        .filter(|v| m.faces[&faces[1]].vertices.contains(v))
        .copied()
        .collect::<Vec<_>>();
    let internal = m
        .edges
        .values_mut()
        .find(|e| pair(e.vertices) == pair([common[0], common[1]]))
        .unwrap();
    internal.seam = true;
    internal.crease = 0.8;
    let p = plan(
        &m,
        &operation(faces.clone(), false, RegionAttributePolicy::GeneratedCharts),
    )
    .unwrap();
    let out = evaluate_reference(&p).unwrap();
    for id in &faces {
        assert_eq!(out.faces[id].corner_uvs, m.faces[id].corner_uvs);
        assert_eq!(out.game_attributes.uv1[id], m.game_attributes.uv1[id]);
        assert_eq!(out.game_attributes.colors[id], m.game_attributes.colors[id]);
    }
    let mapped = common
        .iter()
        .map(|v| {
            let old = m.vertices[v];
            *out.vertices
                .iter()
                .find(|(_, q)| **q == [old[0], old[1], 1.5])
                .unwrap()
                .0
        })
        .collect::<Vec<_>>();
    let edge = out
        .edges
        .values()
        .find(|e| pair(e.vertices) == pair([mapped[0], mapped[1]]))
        .unwrap();
    assert!(edge.seam);
    assert_eq!(edge.crease, 0.8);
    let before = m.clone();
    assert!(
        plan(
            &m,
            &operation(faces.clone(), true, RegionAttributePolicy::GeneratedCharts)
        )
        .is_err()
    );
    assert_eq!(m, before);
    // Each independently ambiguous face-varying channel fails before publication.
    for channel in 0..3 {
        let mut bad = split();
        let faces = top(&bad);
        for id in &faces {
            let uv = bad.faces[id].corner_uvs.clone();
            bad.game_attributes.uv1.insert(*id, uv);
            bad.game_attributes
                .colors
                .insert(*id, vec![[0.2; 4]; bad.faces[id].vertices.len()]);
        }
        let f = faces[1];
        if channel == 0 {
            for u in &mut bad.faces.get_mut(&f).unwrap().corner_uvs {
                u[0] += 10.;
            }
        }
        if channel == 1 {
            for u in bad.game_attributes.uv1.get_mut(&f).unwrap() {
                u[0] += 10.;
            }
        }
        if channel == 2 {
            for c in bad.game_attributes.colors.get_mut(&f).unwrap() {
                c[0] = 0.7;
            }
        }
        let original = bad.clone();
        assert!(
            plan(
                &bad,
                &operation(faces, true, RegionAttributePolicy::GeneratedCharts)
            )
            .is_err()
        );
        assert_eq!(bad, original);
    }
}
#[test]
fn partial_optional_channels_fail_and_legacy_wire_and_behavior_are_preserved() {
    for inset in [true, false] {
        for colors in [true, false] {
            let mut m = split();
            let faces = top(&m);
            let id = faces[0];
            let n = m.faces[&id].vertices.len();
            if colors {
                m.game_attributes.colors.insert(id, vec![[0.2; 4]; n]);
            } else {
                m.game_attributes.uv1.insert(id, vec![[0.; 2]; n]);
            }
            let before = m.clone();
            assert!(
                plan(
                    &m,
                    &operation(faces, inset, RegionAttributePolicy::GeneratedCharts)
                )
                .unwrap_err()
                .to_string()
                .contains("all-or-none")
            );
            assert_eq!(m, before);
        }
        let legacy = operation(top(&cube()), inset, RegionAttributePolicy::Legacy);
        assert!(
            !serde_json::to_string(&legacy)
                .unwrap()
                .contains("attribute_policy")
        );
        let mut m = cube();
        author(&mut m);
        assert!(plan(&m, &legacy).is_err());
        let mut plain = cube();
        let faces = top(&plain);
        let out = eval(
            &plain,
            operation(faces.clone(), inset, RegionAttributePolicy::GeneratedCharts),
        );
        assert!(out.game_attributes.is_empty());
        // Legacy still rejects discontinuous shared UV0, including extrusion.
        plain = split();
        let faces = top(&plain);
        plain.faces.get_mut(&faces[1]).unwrap().corner_uvs[0][0] += 20.;
        assert!(
            plan(
                &plain,
                &operation(faces, inset, RegionAttributePolicy::Legacy)
            )
            .is_err()
        );
    }
}
#[test]
fn concave_and_named_holed_caps_retain_exact_boundary_channels() {
    let shapes = [
        Profile {
            outer: ProfileShape::Polygon {
                points: vec![[0., 0.], [4., 0.], [4., 2.], [2., 2.], [2., 4.], [0., 4.]],
            },
            holes: vec![],
        },
        Profile {
            outer: ProfileShape::Rectangle {
                center: [0., 0.],
                size: [8., 6.],
            },
            holes: vec![ProfileHole {
                name: "vent".into(),
                shape: ProfileShape::Rectangle {
                    center: [0., 0.],
                    size: [2., 2.],
                },
            }],
        },
    ];
    for profile in shapes {
        let mut m = eval(
            &PolyMesh::default(),
            Operation::Primitive(Primitive::Profile { profile }),
        );
        author(&mut m);
        let id = *m.faces.keys().next().unwrap();
        let sf = &m.faces[&id];
        let p = plan(
            &m,
            &operation(vec![id], true, RegionAttributePolicy::GeneratedCharts),
        )
        .unwrap();
        let out = evaluate_reference(&p).unwrap();
        validate(&out).unwrap();
        let cap = p.output_roles["cap"][0];
        let cf = &out.faces[&cap];
        assert_eq!(cf.hole_names, sf.hole_names);
        assert_eq!(cf.vertices.len(), sf.vertices.len());
        // Ring traversal may rotate, so use the distinct UV0 source sample.
        for (i, u) in cf.corner_uvs.iter().enumerate() {
            let k = sf.corner_uvs.iter().position(|old| old == u).unwrap();
            assert_eq!(
                out.game_attributes.uv1[&cap][i],
                m.game_attributes.uv1[&id][k]
            );
            assert_eq!(
                out.game_attributes.colors[&cap][i],
                m.game_attributes.colors[&id][k]
            );
        }
        if !sf.hole_names.is_empty() {
            assert_eq!(p.output_roles["hole_walls.vent"].len(), 4);
        }
        let p2 = plan(
            &out,
            &operation(vec![cap], false, RegionAttributePolicy::GeneratedCharts),
        )
        .unwrap();
        validate(&evaluate_reference(&p2).unwrap()).unwrap();
    }
}

#[test]
fn continuous_partition_merges_channels_and_optional_channel_presence_is_independent() {
    for mask in 0..4 {
        let mut m = split();
        let faces = top(&m);
        for id in &faces {
            let face = &m.faces[id];
            if mask & 1 != 0 {
                m.game_attributes.uv1.insert(
                    *id,
                    face.vertices
                        .iter()
                        .map(|v| {
                            let p = m.vertices[v];
                            [2. * p[0] + p[1], 3. * p[1]]
                        })
                        .collect(),
                );
            }
            if mask & 2 != 0 {
                m.game_attributes.colors.insert(
                    *id,
                    face.vertices
                        .iter()
                        .map(|v| {
                            let p = m.vertices[v];
                            [0.4 + 0.1 * p[0], 0.5 + 0.1 * p[1], 0.2, 0.9]
                        })
                        .collect(),
                );
            }
        }
        // An unrelated optional channel must not force its presence on the selection.
        let remote = *m.faces.keys().find(|id| !faces.contains(id)).unwrap();
        m.game_attributes
            .colors
            .insert(remote, vec![[0.8; 4]; m.faces[&remote].vertices.len()]);
        let p = plan(
            &m,
            &operation(faces.clone(), true, RegionAttributePolicy::GeneratedCharts),
        )
        .unwrap();
        let out = evaluate_reference(&p).unwrap();
        let cap = p.output_roles["cap"][0];
        assert_eq!(p.provenance[&cap], faces);
        assert_eq!(out.game_attributes.uv1.contains_key(&cap), mask & 1 != 0);
        assert_eq!(out.game_attributes.colors.contains_key(&cap), mask & 2 != 0);
        for (i, v) in out.faces[&cap].vertices.iter().enumerate() {
            let q = out.vertices[v];
            let old = [q[0] / 0.75, q[1] / 0.75];
            if mask & 1 != 0 {
                assert_eq!(
                    out.game_attributes.uv1[&cap][i],
                    [2. * old[0] + old[1], 3. * old[1]]
                );
            }
            if mask & 2 != 0 {
                assert_eq!(
                    out.game_attributes.colors[&cap][i],
                    [0.4 + 0.1 * old[0], 0.5 + 0.1 * old[1], 0.2, 0.9]
                );
            }
        }
        assert_eq!(
            out.game_attributes.colors[&remote],
            m.game_attributes.colors[&remote]
        );
        for id in &p.output_roles["sides"] {
            assert_eq!(out.game_attributes.uv1.contains_key(id), mask & 1 != 0);
            assert_eq!(out.game_attributes.colors.contains_key(id), mask & 2 != 0);
        }
    }
}

#[test]
fn extrusion_marks_a_uv1_only_cap_discontinuity() {
    let mut m = split();
    let faces = top(&m);
    for (i, id) in faces.iter().enumerate() {
        m.game_attributes
            .uv1
            .insert(*id, vec![[i as f32, 0.]; m.faces[id].vertices.len()]);
    }
    let p = plan(
        &m,
        &operation(faces.clone(), false, RegionAttributePolicy::GeneratedCharts),
    )
    .unwrap();
    let out = evaluate_reference(&p).unwrap();
    let shared = out.faces[&faces[0]]
        .vertices
        .iter()
        .filter(|v| out.faces[&faces[1]].vertices.contains(v))
        .copied()
        .collect::<Vec<_>>();
    let edge = out
        .edges
        .values()
        .find(|e| pair(e.vertices) == pair([shared[0], shared[1]]))
        .unwrap();
    assert!(edge.seam);
    assert_eq!(edge.crease, 0.);
}

#[test]
fn attributed_inset_cap_extrudes_inward_and_keeps_the_authored_rim() {
    let mut m = cube();
    author(&mut m);
    let inset = plan(
        &m,
        &operation(top(&m), true, RegionAttributePolicy::GeneratedCharts),
    )
    .unwrap();
    let source = evaluate_reference(&inset).unwrap();
    let cap = inset.output_roles["cap"][0];
    let p = plan(
        &source,
        &Operation::ExtrudeRegion {
            faces: vec![cap],
            distance: -0.5,
            attribute_policy: RegionAttributePolicy::GeneratedCharts,
        },
    )
    .unwrap();
    let out = evaluate_reference(&p).unwrap();
    validate(&out).unwrap();
    assert_eq!(out.faces[&cap].corner_uvs, source.faces[&cap].corner_uvs);
    assert_eq!(
        out.game_attributes.uv1[&cap],
        source.game_attributes.uv1[&cap]
    );
    assert_eq!(
        out.game_attributes.colors[&cap],
        source.game_attributes.colors[&cap]
    );
    assert!(
        out.faces[&cap]
            .vertices
            .iter()
            .all(|v| out.vertices[v][2] == 0.5)
    );
    for id in &inset.output_roles["rim"] {
        assert_eq!(out.faces[id], source.faces[id]);
        assert_eq!(out.game_attributes.uv1[id], source.game_attributes.uv1[id]);
        assert_eq!(
            out.game_attributes.colors[id],
            source.game_attributes.colors[id]
        );
    }
}
