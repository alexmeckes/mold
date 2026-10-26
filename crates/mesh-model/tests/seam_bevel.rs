use mesh_model::*;

fn cube() -> PolyMesh {
    evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box { size: [4.; 3] }),
        )
        .unwrap(),
    )
    .unwrap()
}

fn seed(m: &mut PolyMesh) {
    for (&id, f) in &mut m.faces {
        f.material = 3;
        // Different charts at every shared edge, with nonconstant samples.
        f.corner_uvs = f
            .vertices
            .iter()
            .map(|v| {
                let p = m.vertices[v];
                [id.0 as f32 + p[0] + 2. * p[2], p[1] - p[2]]
            })
            .collect();
        m.game_attributes.uv1.insert(
            id,
            f.corner_uvs
                .iter()
                .map(|p| [p[0] * 2., p[1] * 3.])
                .collect(),
        );
        m.game_attributes.colors.insert(
            id,
            f.vertices
                .iter()
                .map(|v| {
                    let p = m.vertices[v];
                    [0.5 + p[0] * 0.1, 0.5 + p[1] * 0.1, 0.5 + p[2] * 0.1, 1.]
                })
                .collect(),
        );
    }
    for e in m.edges.values_mut() {
        e.seam = true;
    }
}

fn same_pair(a: [VertexId; 2], b: [VertexId; 2]) -> bool {
    a.iter().all(|v| b.contains(v))
}

fn check(m: &PolyMesh, edges: Vec<EdgeId>) -> PolyMesh {
    let before = m.clone();
    let p = plan(m, &Operation::BevelEdges { edges, width: 0.25 }).unwrap();
    let out = evaluate_reference(&p).unwrap();
    validate(&out).unwrap();
    assert_eq!(m, &before);
    let patches = p.output_roles["bevel_faces"]
        .iter()
        .chain(&p.output_roles["corner_faces"])
        .copied()
        .collect::<Vec<_>>();
    assert!(!patches.is_empty());
    for (&id, f) in &out.faces {
        assert_eq!(f.material, 3);
        assert!(out.game_attributes.uv1.contains_key(&id));
        assert!(out.game_attributes.colors.contains_key(&id));
        if patches.contains(&id) {
            assert_eq!(out.game_attributes.uv1[&id], f.corner_uvs);
            for (i, j) in f.boundary_corner_pairs().unwrap() {
                let e = out
                    .edges
                    .values()
                    .find(|e| same_pair(e.vertices, [f.vertices[i], f.vertices[j]]))
                    .unwrap();
                assert!(e.seam, "generated chart edge must remain a seam");
            }
        } else {
            // Each retained face samples only its own chart. These affine
            // functions independently predict the exact represented positions.
            for (i, v) in f.vertices.iter().enumerate() {
                let xyz = out.vertices[v];
                let expected = [id.0 as f32 + xyz[0] + 2. * xyz[2], xyz[1] - xyz[2]];
                for k in 0..2 {
                    assert!((f.corner_uvs[i][k] - expected[k]).abs() < 1e-5);
                    assert!(
                        (out.game_attributes.uv1[&id][i][k] - expected[k] * [2., 3.][k]).abs()
                            < 1e-5
                    );
                }
                let color = [
                    0.5 + xyz[0] * 0.1,
                    0.5 + xyz[1] * 0.1,
                    0.5 + xyz[2] * 0.1,
                    1.,
                ];
                for (actual, expected) in out.game_attributes.colors[&id][i].iter().zip(color) {
                    assert!((*actual - expected).abs() < 1e-6);
                }
            }
            if f.vertices == m.faces[&id].vertices {
                assert_eq!(f, &m.faces[&id]);
                assert_eq!(out.game_attributes.uv1[&id], m.game_attributes.uv1[&id]);
                assert_eq!(
                    out.game_attributes.colors[&id],
                    m.game_attributes.colors[&id]
                );
            }
        }
    }
    // Source seams shortened along a cube axis retain the flag, including
    // incident edges that were not selected for beveling.
    for old in m.edges.values() {
        let a = m.vertices[&old.vertices[0]];
        let b = m.vertices[&old.vertices[1]];
        let fixed = (0..3).filter(|&k| a[k] == b[k]).collect::<Vec<_>>();
        for e in out.edges.values().filter(|e| {
            e.vertices
                .iter()
                .all(|v| fixed.iter().all(|&k| out.vertices[v][k] == a[k]))
        }) {
            assert!(e.seam, "shortened authored seam lost its flag");
            assert_eq!(e.crease, 0.);
        }
    }
    out
}

#[test]
fn isolated_seam_bevel_retains_parent_charts_and_shortened_seams() {
    let mut m = cube();
    seed(&mut m);
    let edge = *m.edges.keys().next().unwrap();
    check(&m, vec![edge]);
}

#[test]
fn connected_seam_bevel_handles_two_and_three_edge_corners() {
    for degree in [2, 3] {
        let mut m = cube();
        seed(&mut m);
        let vertex = *m.vertices.keys().next().unwrap();
        let edges = m
            .edges
            .iter()
            .filter(|(_, e)| e.vertices.contains(&vertex))
            .map(|(&id, _)| id)
            .take(degree)
            .collect();
        check(&m, edges);
    }
}

#[test]
fn seam_support_keeps_crease_and_width_rejections_atomic() {
    let mut m = cube();
    seed(&mut m);
    let edge = *m.edges.keys().next().unwrap();
    let before = m.clone();
    for width in [0., -0.25, 2., f32::NAN] {
        assert!(
            plan(
                &m,
                &Operation::BevelEdges {
                    edges: vec![edge],
                    width
                }
            )
            .is_err()
        );
    }
    assert_eq!(m, before);
    m.edges.get_mut(&edge).unwrap().crease = 0.5;
    let adjacent = *m
        .edges
        .iter()
        .find(|(id, e)| **id != edge && e.vertices.contains(&m.edges[&edge].vertices[0]))
        .unwrap()
        .0;
    let before = m.clone();
    assert!(
        plan(
            &m,
            &Operation::BevelEdges {
                edges: vec![edge, adjacent],
                width: 0.25
            }
        )
        .is_err()
    );
    assert_eq!(m, before);
}

#[test]
fn generated_seam_patch_colors_choose_the_incident_chart_without_averaging() {
    let mut m = cube();
    seed(&mut m);
    let edge = *m.edges.keys().next().unwrap();
    for (&id, values) in &mut m.game_attributes.colors {
        for value in values {
            value[3] = id.0 as f32 * 0.01;
        }
    }
    let p = plan(
        &m,
        &Operation::BevelEdges {
            edges: vec![edge],
            width: 0.25,
        },
    )
    .unwrap();
    let out = evaluate_reference(&p).unwrap();
    let patch = p.output_roles["bevel_faces"][0];
    let f = &out.faces[&patch];
    let parents = &p.provenance[&patch];
    assert_eq!(parents.len(), 2);
    for (i, &v) in f.vertices.iter().enumerate() {
        // For an isolated chamfer each new corner lies in exactly one parent
        // face plane, away from their shared source edge.
        let xyz = out.vertices[&v];
        let owner = parents
            .iter()
            .find(|&&id| {
                let sf = &m.faces[&id];
                (0..3).any(|k| {
                    let fixed = m.vertices[&sf.vertices[0]][k];
                    sf.vertices.iter().all(|v| m.vertices[v][k] == fixed) && xyz[k] == fixed
                })
            })
            .unwrap();
        assert_eq!(
            out.game_attributes.colors[&patch][i][3],
            owner.0 as f32 * 0.01
        );
        let color = out.game_attributes.colors[&patch][i];
        for k in 0..3 {
            assert!((color[k] - (0.5 + xyz[k] * 0.1)).abs() < 1e-6);
        }
    }
}

#[test]
fn seam_patch_rejects_partial_optional_channels_without_mutation() {
    for colors in [false, true] {
        let mut m = cube();
        seed(&mut m);
        let edge = *m.edges.keys().next().unwrap();
        let endpoints = m.edges[&edge].vertices;
        let parent = *m
            .faces
            .iter()
            .find(|(_, f)| endpoints.iter().all(|v| f.vertices.contains(v)))
            .unwrap()
            .0;
        if colors {
            m.game_attributes.colors.remove(&parent);
        } else {
            m.game_attributes.uv1.remove(&parent);
        }
        let before = m.clone();
        assert!(
            plan(
                &m,
                &Operation::BevelEdges {
                    edges: vec![edge],
                    width: 0.25
                }
            )
            .is_err()
        );
        assert_eq!(m, before);
    }
}

#[test]
fn single_bevel_and_general_chamfer_use_the_seam_policy() {
    let mut source = cube();
    seed(&mut source);
    let edge = *source.edges.keys().next().unwrap();
    for operation in [
        Operation::Bevel { edge, width: 0.25 },
        Operation::ChamferNetwork {
            edges: vec![edge],
            width: 0.25,
        },
    ] {
        let p = plan(&source, &operation).unwrap();
        let out = evaluate_reference(&p).unwrap();
        let patch = &out.faces[&p.output_roles["bevel_faces"][0]];
        assert_eq!(
            out.game_attributes.uv1[&p.output_roles["bevel_faces"][0]],
            patch.corner_uvs
        );
        for (i, j) in patch.boundary_corner_pairs().unwrap() {
            assert!(
                out.edges
                    .values()
                    .find(|e| same_pair(e.vertices, [patch.vertices[i], patch.vertices[j]]))
                    .unwrap()
                    .seam
            );
        }
        validate(&out).unwrap();
    }
}

#[test]
fn fillet_callers_accept_seams_without_changing_source() {
    let mut source = cube();
    for edge in source.edges.values_mut() {
        edge.seam = true;
    }
    let before = source.clone();
    let edges = source.edges.keys().copied().collect::<Vec<_>>();
    for operation in [
        Operation::FilletEdges {
            edges: vec![edges[0]],
            radius: 0.25,
            segments: 2,
        },
        Operation::FilletNetwork {
            edges,
            radius: 0.25,
            segments: 2,
        },
    ] {
        let output = evaluate_reference(&plan(&source, &operation).unwrap()).unwrap();
        validate(&output).unwrap();
        assert_eq!(source, before);
    }
}
