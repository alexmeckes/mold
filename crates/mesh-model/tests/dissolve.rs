use mesh_model::*;
use std::collections::BTreeMap;
fn eval(m: &PolyMesh, op: Operation) -> (OperationPlan, PolyMesh) {
    let p = plan(m, &op).unwrap();
    let out = evaluate_reference(&p).unwrap();
    (p, out)
}
fn fixture(points: &[[f32; 3]], rings: &[Vec<Vec<usize>>]) -> PolyMesh {
    let mut m = PolyMesh::default();
    for (i, &p) in points.iter().enumerate() {
        m.vertices.insert(VertexId(i as u64 + 1), p);
    }
    m.next_id = points.len() as u64 + 1;
    for boundaries in rings {
        let id = FaceId(m.next_id);
        m.next_id += 1;
        let mut vertices = vec![];
        let mut starts = vec![];
        for (i, r) in boundaries.iter().enumerate() {
            if i > 0 {
                starts.push(vertices.len() as u32);
            }
            vertices.extend(r.iter().map(|&i| VertexId(i as u64 + 1)));
        }
        let uv = vertices
            .iter()
            .map(|v| {
                let p = m.vertices[v];
                [p[0], p[1]]
            })
            .collect::<Vec<_>>();
        m.game_attributes
            .uv1
            .insert(id, uv.iter().map(|p| [p[0] + 2., p[1] - 2.]).collect());
        m.game_attributes.colors.insert(
            id,
            uv.iter()
                .map(|p| [0.5 + p[0] * 0.05, 0.5 + p[1] * 0.05, 0.5, 1.])
                .collect(),
        );
        m.faces.insert(
            id,
            PolyFace {
                vertices,
                corner_uvs: uv,
                material: 2,
                quad_diagonal: None,
                shading: FaceShading::Smooth,
                hole_starts: starts,
                hole_names: (1..boundaries.len()).map(|i| format!("hole{i}")).collect(),
            },
        );
    }
    let mut pairs = BTreeMap::new();
    for f in m.faces.values() {
        for (i, j) in f.boundary_corner_pairs().unwrap() {
            let mut p = [f.vertices[i], f.vertices[j]];
            p.sort();
            pairs.insert(p, ());
        }
    }
    for (vertices, ()) in pairs {
        m.edges.insert(
            EdgeId(m.next_id),
            PolyEdge {
                vertices,
                seam: false,
                crease: 0.,
            },
        );
        m.next_id += 1;
    }
    validate(&m).unwrap();
    m
}
fn area(m: &PolyMesh) -> f64 {
    let t = triangulate(m).unwrap();
    t.mesh
        .triangles
        .iter()
        .map(|tri| {
            let [a, b, c] = tri.map(|i| t.mesh.positions[i as usize].map(f64::from));
            let u = std::array::from_fn::<_, 3, _>(|k| b[k] - a[k]);
            let v = std::array::from_fn::<_, 3, _>(|k| c[k] - a[k]);
            let n = [
                u[1] * v[2] - u[2] * v[1],
                u[2] * v[0] - u[0] * v[2],
                u[0] * v[1] - u[1] * v[0],
            ];
            n.iter().map(|v| v * v).sum::<f64>().sqrt() * 0.5
        })
        .sum()
}
fn chain() -> PolyMesh {
    fixture(
        &[
            [0., 0., 0.],
            [1., 0., 0.],
            [2., 0., 0.],
            [3., 0., 0.],
            [0., 1., 0.],
            [1., 1., 0.],
            [2., 1., 0.],
            [3., 1., 0.],
        ],
        &[
            vec![vec![0, 1, 5, 4]],
            vec![vec![1, 2, 6, 5]],
            vec![vec![2, 3, 7, 6]],
        ],
    )
}
#[test]
fn edge_chains_and_face_regions_merge_all_parents_without_changing_affine_fields() {
    let m = chain();
    let before = m.clone();
    let edges = m
        .edges
        .iter()
        .filter(|(_, e)| {
            let a = m.vertices[&e.vertices[0]];
            let b = m.vertices[&e.vertices[1]];
            a[0] == b[0] && a[0] > 0. && a[0] < 3.
        })
        .map(|(&id, _)| id)
        .collect::<Vec<_>>();
    for op in [
        Operation::DissolveEdgesRegion { edges },
        Operation::DissolveFaces {
            faces: m.faces.keys().copied().collect(),
        },
    ] {
        let (p, out) = eval(&m, op);
        assert_eq!(m, before);
        assert_eq!(out.faces.len(), 1);
        assert_eq!(area(&out), 3.);
        let id = p.output_roles["faces"][0];
        assert_eq!(
            p.provenance[&id],
            m.faces.keys().copied().collect::<Vec<_>>()
        );
        let f = &out.faces[&id];
        assert_eq!(f.material, 2);
        assert_eq!(f.shading, FaceShading::Smooth);
        for (i, v) in f.vertices.iter().enumerate() {
            let q = out.vertices[v];
            assert_eq!(f.corner_uvs[i], [q[0], q[1]]);
            assert_eq!(out.game_attributes.uv1[&id][i], [q[0] + 2., q[1] - 2.]);
            assert_eq!(
                out.game_attributes.colors[&id][i],
                [0.5 + q[0] * 0.05, 0.5 + q[1] * 0.05, 0.5, 1.]
            );
        }
    }
}
#[test]
fn face_union_retains_hole_and_outer_ring_and_removes_interior_vertex() {
    let m = fixture(
        &[
            [-2., -2., 0.],
            [2., -2., 0.],
            [2., 2., 0.],
            [-2., 2., 0.],
            [-1., -1., 0.],
            [1., -1., 0.],
            [1., 1., 0.],
            [-1., 1., 0.],
        ],
        &[
            vec![vec![0, 1, 5, 4]],
            vec![vec![1, 2, 6, 5]],
            vec![vec![2, 3, 7, 6]],
            vec![vec![3, 0, 4, 7]],
        ],
    );
    let (p, out) = eval(
        &m,
        Operation::DissolveFaces {
            faces: m.faces.keys().copied().collect(),
        },
    );
    let f = &out.faces[&p.output_roles["faces"][0]];
    assert_eq!(f.hole_starts, vec![4]);
    assert_eq!(f.hole_names, vec!["region_hole_0"]);
    assert_eq!(area(&out), 12.);
    assert_eq!(out.vertices.len(), 8);
}
#[test]
fn selected_collinear_vertices_are_removed_coherently() {
    let (_, m) = eval(
        &PolyMesh::default(),
        Operation::Primitive(Primitive::Box { size: [2.; 3] }),
    );
    let edge = *m.edges.keys().next().unwrap();
    let (p, mut split) = eval(
        &m,
        Operation::SplitEdges {
            edges: vec![edge],
            fractions: vec![0.25, 0.5],
        },
    );
    for (&id, f) in &split.faces {
        split.game_attributes.uv1.insert(
            id,
            f.corner_uvs
                .iter()
                .map(|uv| [uv[0] + id.0 as f32, uv[1]])
                .collect(),
        );
        split
            .game_attributes
            .colors
            .insert(id, vec![[0.1, 0.2, 0.3, 1.]; f.vertices.len()]);
    }
    let (before_area, before_faces) = (area(&split), split.faces.len());
    let (_, out) = eval(
        &split,
        Operation::DissolveVertices {
            vertices: p.vertex_roles["inserted"].clone(),
        },
    );
    assert_eq!(area(&out), before_area);
    assert_eq!(out.faces.len(), before_faces);
    assert_eq!(out.vertices, m.vertices);
    for (&id, f) in &m.faces {
        assert_eq!(&out.faces[&id], f);
    }
}
#[test]
fn discontinuities_noncollinear_corners_and_protected_edges_reject_without_mutation() {
    let m = chain();
    for kind in 0..5 {
        let mut bad = m.clone();
        let faces = bad.faces.keys().copied().collect::<Vec<_>>();
        let op = match kind {
            0 => {
                bad.faces.get_mut(&faces[1]).unwrap().corner_uvs[0][0] += 0.1;
                Operation::DissolveFaces { faces }
            }
            1 => {
                bad.game_attributes.colors.get_mut(&faces[1]).unwrap()[1][0] += 0.1;
                Operation::DissolveFaces { faces }
            }
            2 => {
                let e = *bad
                    .edges
                    .iter()
                    .find(|(_, e)| e.vertices == [VertexId(2), VertexId(6)])
                    .unwrap()
                    .0;
                bad.edges.get_mut(&e).unwrap().seam = true;
                Operation::DissolveFaces { faces }
            }
            3 => Operation::DissolveVertices {
                vertices: vec![VertexId(1)],
            },
            _ => {
                bad.game_attributes.uv1.remove(&faces[0]);
                Operation::DissolveFaces { faces }
            }
        };
        let before = bad.clone();
        assert!(plan(&bad, &op).is_err());
        assert_eq!(bad, before);
    }
}
#[test]
fn vertex_dissolve_rejects_boundary_linear_corner_with_nonaffine_interior_field() {
    let mut m = fixture(
        &[
            [0., 0., 0.],
            [1., 0., 0.],
            [2., 0., 0.],
            [2., 2., 0.],
            [0., 2., 0.],
        ],
        &[vec![vec![0, 1, 2, 3, 4]]],
    );
    let id = *m.faces.keys().next().unwrap();
    m.faces.get_mut(&id).unwrap().corner_uvs =
        vec![[0., 0.], [0.5, 0.], [1., 0.], [0.25, 1.], [0., 1.]];
    let before = m.clone();
    assert!(
        plan(
            &m,
            &Operation::DissolveVertices {
                vertices: vec![VertexId(2)]
            }
        )
        .is_err()
    );
    assert_eq!(m, before);
}
