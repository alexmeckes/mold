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
        let op = Operation::ConnectedBevel {
            edges: edges[..count].to_vec(),
            width: 0.1,
        };
        let p = plan(&m, &op).unwrap();
        let out = evaluate_reference(&p).unwrap();
        closed(&out);
        assert_eq!(p.output_roles["bevel_faces"].len(), count);
        assert_eq!(
            p.output_roles["junction_faces"].len(),
            if count == 1 {
                0
            } else if count == 2 {
                2
            } else {
                4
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
                &Operation::ConnectedBevel {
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
            &Operation::ConnectedBevel {
                edges: edges.clone(),
                width,
            },
        )
        .unwrap();
        closed(&evaluate_reference(&p).unwrap());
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
                &Operation::ConnectedBevel {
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
            &Operation::ConnectedBevel {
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
            &Operation::ConnectedBevel {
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
            p[k] += [1.95, -0.95, 0.25][k];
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
        &Operation::ConnectedBevel {
            edges: vec![edge],
            width: 0.1,
        },
    )
    .err()
    .expect("remote faces must cross the new chamfer");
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
            &Operation::ConnectedBevel {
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
