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
