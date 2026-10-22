use mesh_model::*;
use std::collections::BTreeMap;
fn cube() -> PolyMesh {
    evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box { size: [2.; 3] }),
        )
        .unwrap(),
    )
    .unwrap()
}
fn closed(m: &PolyMesh) {
    validate(m).unwrap();
    let mut counts = BTreeMap::new();
    for f in m.faces.values() {
        for (i, j) in f.boundary_corner_pairs().unwrap() {
            let mut pair = [f.vertices[i], f.vertices[j]];
            pair.sort();
            *counts.entry(pair).or_insert(0) += 1;
        }
    }
    assert!(counts.values().all(|n| *n == 2));
}
#[test]
fn explicit_junction_panels_and_open_ends() {
    let m = cube();
    let v = *m.vertices.keys().next().unwrap();
    let edges = m
        .edges
        .iter()
        .filter_map(|(&id, e)| e.vertices.contains(&v).then_some(id))
        .collect::<Vec<_>>();
    for count in [1, 2, 3] {
        let op = Operation::RoundedBevel {
            segments: 4,
            edges: edges[..count].to_vec(),
            width: 0.1,
        };
        let p = plan(&m, &op).unwrap();
        let out = evaluate_reference(&p).unwrap();
        closed(&out);
        assert_eq!(p.output_roles["bevel_faces"].len(), count * 4);
        assert_eq!(
            p.output_roles["junction_faces"].len(),
            if count == 1 {
                0
            } else if count == 2 {
                30
            } else {
                36
            }
        );
        assert_eq!(
            p.output_roles["termination_faces"].len(),
            count + usize::from(count == 1)
        );
        let mut reversed = edges[..count].to_vec();
        reversed.reverse();
        assert_eq!(
            p,
            plan(
                &m,
                &Operation::RoundedBevel {
                    segments: 4,
                    edges: reversed,
                    width: 0.1
                }
            )
            .unwrap()
        );
    }
}
#[test]
fn u_outline_mixed_sign_three_way_and_open_chain() {
    let p = Profile {
        outer: ProfileShape::Polygon {
            points: vec![
                [-3., -2.],
                [3., -2.],
                [3., 2.],
                [2., 2.],
                [2., -1.],
                [-2., -1.],
                [-2., 2.],
                [-3., 2.],
            ],
        },
        holes: vec![],
    };
    let flat = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Profile { profile: p }),
        )
        .unwrap(),
    )
    .unwrap();
    let m = evaluate_reference(
        &plan(
            &flat,
            &Operation::ExtrudeProfile {
                face: *flat.faces.keys().next().unwrap(),
                height: 0.5,
            },
        )
        .unwrap(),
    )
    .unwrap();
    let edges = m
        .edges
        .iter()
        .filter_map(|(&id, e)| {
            e.vertices
                .iter()
                .all(|v| m.vertices[v][0] >= -2.01)
                .then_some(id)
        })
        .collect::<Vec<_>>();
    assert_eq!(edges.len(), 16);
    for width in [0.025, 0.04, 0.055] {
        let p = plan(
            &m,
            &Operation::RoundedBevel {
                segments: 4,
                edges: edges.clone(),
                width,
            },
        )
        .unwrap();
        let output = evaluate_reference(&p).unwrap();
        closed(&output);
        assert!(
            output.vertices.values().all(|p| p[2] >= 0. && p[2] <= 0.5),
            "mixed U junctions must stay within the supporting cap planes"
        );
        assert!(!p.output_roles["junction_faces"].is_empty());
    }
}

#[test]
fn invalid_width_precision_and_protected_neighborhoods_reject_without_mutation() {
    let source = cube();
    let edge = *source.edges.keys().next().unwrap();
    for width in [0., -0.1, f32::NAN, f32::INFINITY, 0.6] {
        assert!(
            plan(
                &source,
                &Operation::RoundedBevel {
                    segments: 4,
                    edges: vec![edge],
                    width
                }
            )
            .is_err()
        );
    }
    let mut shifted = source.clone();
    for p in shifted.vertices.values_mut() {
        for value in p {
            *value += 10000.;
        }
    }
    assert!(
        plan(
            &shifted,
            &Operation::RoundedBevel {
                segments: 4,
                edges: vec![edge],
                width: 0.1
            }
        )
        .is_err()
    );
    let mut creased = source.clone();
    creased.edges.get_mut(&edge).unwrap().crease = 0.5;
    assert!(
        plan(
            &creased,
            &Operation::RoundedBevel {
                segments: 4,
                edges: vec![edge],
                width: 0.1
            }
        )
        .is_err()
    );
    assert_eq!(source, cube());
}

#[test]
fn reentrant_fill_reaching_a_remote_component_rejects_exactly() {
    let profile = Profile {
        outer: ProfileShape::Polygon {
            points: vec![
                [-3., -2.],
                [3., -2.],
                [3., 2.],
                [2., 2.],
                [2., -1.],
                [-2., -1.],
                [-2., 2.],
                [-3., 2.],
            ],
        },
        holes: vec![],
    };
    let flat = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Profile { profile }),
        )
        .unwrap(),
    )
    .unwrap();
    let mut source = evaluate_reference(
        &plan(
            &flat,
            &Operation::ExtrudeProfile {
                face: *flat.faces.keys().next().unwrap(),
                height: 0.5,
            },
        )
        .unwrap(),
    )
    .unwrap();
    let edge = *source
        .edges
        .iter()
        .find(|(_, e)| {
            e.vertices.iter().all(|v| {
                let p = source.vertices[v];
                p[0] == 2. && p[1] == -1.
            })
        })
        .unwrap()
        .0;
    let remote = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box {
                size: [0.01, 0.01, 0.1],
            }),
        )
        .unwrap(),
    )
    .unwrap();
    let offset = source.next_id;
    for (id, mut p) in remote.vertices {
        for k in 0..3 {
            p[k] += [1.97, -0.97, 0.25][k];
        }
        source.vertices.insert(VertexId(id.0 + offset), p);
    }
    for (id, mut f) in remote.faces {
        for v in &mut f.vertices {
            v.0 += offset;
        }
        source.faces.insert(FaceId(id.0 + offset), f);
    }
    for (id, mut e) in remote.edges {
        for v in &mut e.vertices {
            v.0 += offset;
        }
        source.edges.insert(EdgeId(id.0 + offset), e);
    }
    source.next_id += remote.next_id;
    validate(&source).unwrap();
    let before = source.clone();
    let error = plan(
        &source,
        &Operation::RoundedBevel {
            segments: 4,
            edges: vec![edge],
            width: 0.1,
        },
    )
    .expect_err("remote faces must cross the new chamfer");
    assert!(matches!(error, ModelError::Intersection { .. }), "{error}");
    assert_eq!(source, before);
}

#[test]
fn source_seam_does_not_spread_to_a_near_collinear_disconnected_component() {
    let mut source = cube();
    let selected = *source
        .edges
        .iter()
        .find(|(_, e)| {
            e.vertices.iter().all(|v| {
                let p = source.vertices[v];
                p[1] == 1. && p[2] == 1.
            })
        })
        .unwrap()
        .0;
    let seam = *source
        .edges
        .iter()
        .find(|(_, e)| {
            e.vertices.iter().all(|v| {
                let p = source.vertices[v];
                p[0] == 1. && p[1] == 1.
            })
        })
        .unwrap()
        .0;
    source.edges.get_mut(&seam).unwrap().seam = true;
    let remote = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box {
                size: [0.0001, 0.0001, 1.],
            }),
        )
        .unwrap(),
    )
    .unwrap();
    let offset_id = source.next_id;
    let offset = 1.000_000_1_f32 + 0.00005;
    for (id, mut p) in remote.vertices {
        p[0] += offset;
        p[1] += offset;
        source.vertices.insert(VertexId(id.0 + offset_id), p);
    }
    for (id, mut f) in remote.faces {
        for v in &mut f.vertices {
            v.0 += offset_id;
        }
        source.faces.insert(FaceId(id.0 + offset_id), f);
    }
    for (id, mut e) in remote.edges {
        for v in &mut e.vertices {
            v.0 += offset_id;
        }
        source.edges.insert(EdgeId(id.0 + offset_id), e);
    }
    source.next_id += remote.next_id;
    validate(&source).unwrap();
    let before = source
        .edges
        .iter()
        .filter(|(id, _)| id.0 >= offset_id)
        .map(|(&id, e)| (id, e.clone()))
        .collect::<BTreeMap<_, _>>();
    let result = evaluate_reference(
        &plan(
            &source,
            &Operation::RoundedBevel {
                segments: 4,
                edges: vec![selected],
                width: 0.25,
            },
        )
        .unwrap(),
    )
    .unwrap();
    for (id, edge) in before {
        assert_eq!(
            result.edges[&id], edge,
            "a disconnected edge must keep its original flags"
        );
    }
    closed(&result);
}

fn skew_box() -> PolyMesh {
    let mut mesh = cube();
    for p in mesh.vertices.values_mut() {
        *p = [p[0] + 0.25 * p[1] + 0.125 * p[2], p[1] + 0.25 * p[2], p[2]];
    }
    mesh
}
fn uv0(p: [f32; 3]) -> [f32; 2] {
    [p[0] + 0.3 * p[2], p[1] - 0.2 * p[2]]
}
fn uv1(p: [f32; 3]) -> [f32; 2] {
    [2. * p[0] - 0.25 * p[1], p[2]]
}
fn color(p: [f32; 3]) -> [f32; 4] {
    [0.5 + 0.1 * p[0], 0.5 + 0.1 * p[1], 0.5 + 0.1 * p[2], 0.75]
}
fn close<const N: usize>(a: [f32; N], b: [f32; N]) {
    assert!((0..N).all(|k| (a[k] - b[k]).abs() < 3e-6), "{a:?} != {b:?}");
}
#[test]
fn attributed_oblique_caps_retain_affine_charts_and_generate_explicit_patch_charts() {
    let mut source = skew_box();
    for (&id, f) in &mut source.faces {
        f.corner_uvs = f.vertices.iter().map(|v| uv0(source.vertices[v])).collect();
        source.game_attributes.uv1.insert(
            id,
            f.vertices.iter().map(|v| uv1(source.vertices[v])).collect(),
        );
        source.game_attributes.colors.insert(
            id,
            f.vertices
                .iter()
                .map(|v| color(source.vertices[v]))
                .collect(),
        );
        f.material = id.0 as u32;
        f.shading = if id.0 % 2 == 0 {
            FaceShading::Smooth
        } else {
            FaceShading::Flat
        };
    }
    let original = source.clone();
    let vertex = *source.vertices.keys().next().unwrap();
    let edges = source
        .edges
        .iter()
        .filter_map(|(&id, e)| e.vertices.contains(&vertex).then_some(id))
        .collect::<Vec<_>>();
    for count in [1, 2, 3] {
        let p = plan(
            &source,
            &Operation::RoundedBevel {
                edges: edges[..count].to_vec(),
                width: 0.125,
                segments: 5,
            },
        )
        .unwrap();
        let mesh = evaluate_reference(&p).unwrap();
        closed(&mesh);
        for &id in &p.output_roles["modified_faces"] {
            let f = &mesh.faces[&id];
            assert_eq!(f.material, source.faces[&id].material);
            assert_eq!(f.shading, source.faces[&id].shading);
            for (i, v) in f.vertices.iter().enumerate() {
                close(f.corner_uvs[i], uv0(mesh.vertices[v]));
                close(mesh.game_attributes.uv1[&id][i], uv1(mesh.vertices[v]));
                close(mesh.game_attributes.colors[&id][i], color(mesh.vertices[v]));
            }
        }
        for &id in p.output_roles["bevel_faces"]
            .iter()
            .chain(&p.output_roles["junction_faces"])
        {
            let f = &mesh.faces[&id];
            let parent = *p.provenance[&id].iter().min().unwrap();
            assert_eq!(f.material, source.faces[&parent].material);
            assert_eq!(f.shading, source.faces[&parent].shading);
            assert_eq!(f.corner_uvs, mesh.game_attributes.uv1[&id]);
            let values = &source.game_attributes.colors[&parent];
            let mean = std::array::from_fn(|k| {
                (values.iter().map(|c| c[k] as f64).sum::<f64>() / values.len() as f64) as f32
            });
            for c in &mesh.game_attributes.colors[&id] {
                close(*c, mean);
            }
            assert!(
                mesh.edges
                    .values()
                    .filter(|e| f.vertices.contains(&e.vertices[0])
                        && f.vertices.contains(&e.vertices[1]))
                    .all(|e| e.seam)
            );
        }
        for (&id, f) in &source.faces {
            if !p.output_roles["modified_faces"].contains(&id) {
                assert_eq!(mesh.faces[&id], *f);
                assert_eq!(
                    mesh.game_attributes.uv1[&id],
                    source.game_attributes.uv1[&id]
                );
                assert_eq!(
                    mesh.game_attributes.colors[&id],
                    source.game_attributes.colors[&id]
                );
            }
        }
    }
    assert_eq!(source, original);
    let mut partial = source.clone();
    let edge = &source.edges[&edges[0]];
    let parents = source
        .faces
        .iter()
        .filter_map(|(&id, f)| {
            edge.vertices
                .iter()
                .all(|v| f.vertices.contains(v))
                .then_some(id)
        })
        .collect::<Vec<_>>();
    for colors in [false, true] {
        if colors {
            partial.game_attributes.colors.remove(&parents[0]);
        } else {
            partial.game_attributes.uv1.remove(&parents[0]);
        }
        let before = partial.clone();
        assert!(
            plan(
                &partial,
                &Operation::RoundedBevel {
                    edges: vec![edges[0]],
                    width: 0.125,
                    segments: 5
                }
            )
            .is_err()
        );
        assert_eq!(partial, before);
        partial = source.clone();
    }
}

#[test]
fn invalid_sampling_selection_and_disconnected_networks_reject() {
    let source = cube();
    let edge = *source.edges.keys().next().unwrap();
    for segments in [0, 1, 17, u32::MAX] {
        assert!(
            plan(
                &source,
                &Operation::RoundedBevel {
                    edges: vec![edge],
                    width: 0.125,
                    segments
                }
            )
            .is_err()
        );
    }
    for edges in [vec![], vec![edge, edge], vec![EdgeId(u64::MAX)]] {
        assert!(
            plan(
                &source,
                &Operation::RoundedBevel {
                    edges,
                    width: 0.125,
                    segments: 4
                }
            )
            .is_err()
        );
    }
    let ends = source.edges[&edge].vertices;
    let other = *source
        .edges
        .iter()
        .find(|(_, e)| e.vertices.iter().all(|v| !ends.contains(v)))
        .unwrap()
        .0;
    assert!(
        plan(
            &source,
            &Operation::RoundedBevel {
                edges: vec![edge, other],
                width: 0.125,
                segments: 4
            }
        )
        .is_err()
    );
}

#[test]
fn reflex_color_extrapolation_rejects_instead_of_clamping() {
    let flat = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Profile {
                profile: Profile {
                    outer: ProfileShape::Polygon {
                        points: vec![[0., 0.], [3., 0.], [3., 1.], [1., 1.], [1., 3.], [0., 3.]],
                    },
                    holes: vec![],
                },
            }),
        )
        .unwrap(),
    )
    .unwrap();
    let mut source = evaluate_reference(
        &plan(
            &flat,
            &Operation::ExtrudeProfile {
                face: *flat.faces.keys().next().unwrap(),
                height: 1.,
            },
        )
        .unwrap(),
    )
    .unwrap();
    let edges = source
        .edges
        .iter()
        .filter_map(|(&id, e)| {
            (e.vertices.iter().all(|v| source.vertices[v][2] == 1.)
                && e.vertices
                    .iter()
                    .any(|v| source.vertices[v][0] == 1. && source.vertices[v][1] == 1.))
            .then_some(id)
        })
        .collect::<Vec<_>>();
    assert_eq!(edges.len(), 2);
    for (&id, f) in &source.faces {
        source.game_attributes.colors.insert(
            id,
            f.vertices
                .iter()
                .map(|v| {
                    if source.vertices[v][0] == 1. && source.vertices[v][1] == 1. {
                        [1.; 4]
                    } else {
                        [0.; 4]
                    }
                })
                .collect(),
        );
    }
    validate(&source).unwrap();
    let original = source.clone();
    let error = plan(
        &source,
        &Operation::RoundedBevel {
            edges,
            width: 0.125,
            segments: 5,
        },
    )
    .unwrap_err();
    assert!(error.to_string().contains("colors"), "{error}");
    assert_eq!(source, original);
}

#[test]
fn open_and_incident_creased_neighborhoods_reject() {
    let source = cube();
    let edge = *source.edges.keys().next().unwrap();
    let v = source.edges[&edge].vertices[0];
    let neighbor = *source
        .edges
        .iter()
        .find(|(id, e)| **id != edge && e.vertices.contains(&v))
        .unwrap()
        .0;
    let mut protected = source.clone();
    protected.edges.get_mut(&neighbor).unwrap().crease = 0.25;
    assert!(
        plan(
            &protected,
            &Operation::RoundedBevel {
                edges: vec![edge],
                width: 0.125,
                segments: 4
            }
        )
        .is_err()
    );
    let delete = *source
        .faces
        .iter()
        .find(|(_, f)| f.vertices.contains(&v))
        .unwrap()
        .0;
    let open = evaluate_reference(
        &plan(
            &source,
            &Operation::DeleteFaces {
                faces: vec![delete],
            },
        )
        .unwrap(),
    )
    .unwrap();
    let edge = *open
        .edges
        .iter()
        .find(|(_, e)| e.vertices.contains(&v))
        .unwrap()
        .0;
    assert!(
        plan(
            &open,
            &Operation::RoundedBevel {
                edges: vec![edge],
                width: 0.125,
                segments: 4
            }
        )
        .is_err()
    );
}

#[test]
fn mixed_junction_interiors_respect_globally_supporting_cap_planes() {
    let flat = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Profile {
                profile: Profile {
                    outer: ProfileShape::Polygon {
                        points: vec![
                            [-3., -2.],
                            [3., -2.],
                            [3., 1.],
                            [2., 2.],
                            [-3., 2.],
                            [-3., 0.7],
                            [-2.6, 0.7],
                            [-2.6, -0.7],
                            [-3., -0.7],
                        ],
                    },
                    holes: vec![],
                },
            }),
        )
        .unwrap(),
    )
    .unwrap();
    let source = evaluate_reference(
        &plan(
            &flat,
            &Operation::ExtrudeProfile {
                face: *flat.faces.keys().next().unwrap(),
                height: 0.8,
            },
        )
        .unwrap(),
    )
    .unwrap();
    let edges = source.edges.keys().copied().collect::<Vec<_>>();
    assert_eq!(edges.len(), 27);
    for segments in [3, 8] {
        let p = plan(
            &source,
            &Operation::RoundedBevel {
                edges: edges.clone(),
                width: 0.065,
                segments,
            },
        )
        .unwrap();
        let mesh = evaluate_reference(&p).unwrap();
        closed(&mesh);
        for id in &p.output_roles["junction_faces"] {
            assert!(
                mesh.faces[id]
                    .vertices
                    .iter()
                    .all(|v| mesh.vertices[v][2] >= 0. && mesh.vertices[v][2] <= 0.8),
                "junction {id:?} leaves the original flat base/top envelope"
            );
        }
    }
}
