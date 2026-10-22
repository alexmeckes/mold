use mesh_model::*;
use std::collections::{BTreeMap, BTreeSet};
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
fn shear(mut m: PolyMesh) -> PolyMesh {
    for p in m.vertices.values_mut() {
        let [x, y, z] = *p;
        *p = [x + 0.3 * y + 0.2 * z, y + 0.15 * z, z];
    }
    validate(&m).unwrap();
    m
}
fn at(m: &PolyMesh, v: VertexId) -> Vec<EdgeId> {
    m.edges
        .iter()
        .filter(|(_, e)| e.vertices.contains(&v))
        .map(|(&id, _)| id)
        .collect()
}
fn run(m: &PolyMesh, edges: Vec<EdgeId>, segments: u32) -> OperationPlan {
    plan(
        m,
        &Operation::LocalBevel {
            edges,
            width: 0.12,
            segments,
        },
    )
    .unwrap()
}
fn closed(m: &PolyMesh) {
    let mut counts = BTreeMap::new();
    for f in m.faces.values() {
        for (i, j) in f.boundary_corner_pairs().unwrap() {
            let mut p = [f.vertices[i], f.vertices[j]];
            p.sort();
            *counts.entry(p).or_insert(0) += 1;
        }
    }
    assert!(counts.values().all(|n| *n == 2));
    validate(m).unwrap();
}
#[test]
fn skew_chain_and_three_way_spatial_miters() {
    let m = shear(cube());
    let v = *m.vertices.keys().next().unwrap();
    let edges = at(&m, v);
    for count in [2, 3] {
        let p = run(&m, edges[..count].to_vec(), 4);
        let result = evaluate_reference(&p).unwrap();
        closed(&result);
        assert!(!p.output_roles["bevel_faces"].is_empty());
        assert!(result.faces.len() > m.faces.len());
        let mut reverse = edges[..count].to_vec();
        reverse.reverse();
        assert_eq!(p, run(&m, reverse, 4));
    }
}
#[test]
fn arbitrary_valence_convex_pyramid_and_single_edge() {
    let m = collision::hull(&[
        [-1., -1., 0.],
        [1., -1., 0.],
        [1., 1., 0.],
        [-1., 1., 0.],
        [0., 0., 2.],
    ])
    .unwrap();
    let apex = *m.vertices.iter().find(|(_, p)| p[2] > 1.9).unwrap().0;
    let edges = at(&m, apex);
    assert_eq!(edges.len(), 4);
    for count in [1, 2, 3, 4] {
        let p = run(&m, edges[..count].to_vec(), 3);
        closed(&evaluate_reference(&p).unwrap());
    }
}
#[test]
fn face_attributes_materials_provenance_and_disjoint_component_stay_explicit() {
    let mut m = shear(cube());
    let appended = plan(
        &m,
        &Operation::Game(game::GameOperation::Create {
            surface: game::Surface::SegmentedBox {
                size: [1.; 3],
                divisions: [1; 3],
            },
            origin: [5., 0., 0.],
            material: 9,
        }),
    )
    .unwrap();
    let outside = appended.output_roles["faces"].clone();
    m = evaluate_reference(&appended).unwrap();
    let protected = *m
        .edges
        .iter()
        .find(|(_, e)| e.vertices.iter().all(|v| m.vertices[v][0] > 4.))
        .unwrap()
        .0;
    m.edges.get_mut(&protected).unwrap().crease = 0.8;
    let old_policies = m.edges.clone();
    for (&id, f) in &mut m.faces {
        f.material = (id.0 % 17) as u32;
        f.corner_uvs = f
            .vertices
            .iter()
            .map(|v| {
                let p = m.vertices[v];
                [p[0] + p[2], p[1]]
            })
            .collect();
        m.game_attributes
            .uv1
            .insert(id, vec![[0.25, 0.75]; f.vertices.len()]);
        m.game_attributes
            .colors
            .insert(id, vec![[0.2, 0.4, 0.6, 1.]; f.vertices.len()]);
    }
    let v = *m.vertices.keys().next().unwrap();
    let p = run(&m, at(&m, v)[..2].to_vec(), 3);
    let out = evaluate_reference(&p).unwrap();
    closed(&out);
    for id in outside {
        assert_eq!(out.faces[&id], m.faces[&id]);
    }
    for (id, edge) in old_policies {
        if edge.vertices.iter().all(|v| m.vertices[v][0] > 4.) {
            assert_eq!(out.edges[&id], edge);
        }
    }

    for (&id, f) in &out.faces {
        assert_eq!(
            out.game_attributes.uv1[&id],
            vec![[0.25, 0.75]; f.vertices.len()]
        );
        assert_eq!(
            out.game_attributes.colors[&id],
            vec![[0.2, 0.4, 0.6, 1.]; f.vertices.len()]
        );
        let parents = &p.provenance[&id];
        assert!(!parents.is_empty());
        assert!(parents.iter().all(|id| m.faces.contains_key(id)));
        if p.output_roles["bevel_faces"].contains(&id) {
            assert_eq!(f.material, m.faces[&parents[0]].material);
        } else {
            for (&v, uv) in f.vertices.iter().zip(&f.corner_uvs) {
                let pos = out.vertices[&v];
                assert!((uv[0] - pos[0] - pos[2]).abs() < 1e-5);
                assert!((uv[1] - pos[1]).abs() < 1e-5);
            }
        }
    }
    assert!(out.edges.values().any(|e| e.seam));
}
#[test]
fn invalid_or_unsupported_bevel_rejects_without_source_mutation() {
    let m = shear(cube());
    let v = *m.vertices.keys().next().unwrap();
    let edges = at(&m, v);
    let before = m.clone();
    for (width, segments, ids) in [
        (0., 3, edges[..2].to_vec()),
        (5., 3, edges[..2].to_vec()),
        (0.1, 0, edges[..2].to_vec()),
        (0.1, 17, edges[..2].to_vec()),
        (0.1, 3, vec![edges[0], edges[0]]),
    ] {
        assert!(
            plan(
                &m,
                &Operation::LocalBevel {
                    edges: ids,
                    width,
                    segments
                }
            )
            .is_err()
        );
    }
    assert_eq!(before, m);
    let mut protected = m.clone();
    protected.edges.get_mut(&edges[0]).unwrap().crease = 1.;
    assert!(
        plan(
            &protected,
            &Operation::LocalBevel {
                edges: edges[..2].to_vec(),
                width: 0.1,
                segments: 3
            }
        )
        .is_err()
    );
    let mut attributed = m.clone();
    let face = *attributed.faces.keys().next().unwrap();
    attributed.game_attributes.colors.insert(
        face,
        vec![[0.2, 0.2, 0.2, 1.]; attributed.faces[&face].vertices.len()],
    );
    assert!(
        plan(
            &attributed,
            &Operation::LocalBevel {
                edges: edges.clone(),
                width: 0.1,
                segments: 3
            }
        )
        .is_err()
    );
    let mut concave = cube();
    let v = *concave.vertices.keys().next().unwrap();
    concave.vertices.get_mut(&v).unwrap()[0] = 0.2;
    for f in concave.faces.values_mut() {
        if f.vertices.contains(&v) {
            f.quad_diagonal = Some(QuadDiagonal::ZeroTwo);
        }
    }
    validate(&concave).unwrap();
    assert!(
        plan(
            &concave,
            &Operation::LocalBevel {
                edges: at(&concave, v),
                width: 0.1,
                segments: 3
            }
        )
        .is_err()
    );
    let selected = edges.into_iter().collect::<BTreeSet<_>>();
    assert!(!selected.is_empty());
}

#[test]
fn untouched_face_surface_definition_is_retained() {
    let mut m = shear(cube());
    let v = *m.vertices.keys().next().unwrap();
    let edges = at(&m, v)[..2].to_vec();
    let preliminary = run(&m, edges.clone(), 2);
    let untouched = *m
        .faces
        .keys()
        .find(|id| !preliminary.output_roles["modified_faces"].contains(id))
        .unwrap();
    m.faces.get_mut(&untouched).unwrap().quad_diagonal = Some(QuadDiagonal::OneThree);
    let out = evaluate_reference(&run(&m, edges, 2)).unwrap();
    assert_eq!(out.faces[&untouched], m.faces[&untouched]);
}
