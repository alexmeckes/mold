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
#[test]
fn bent_path_crosses_faces_with_shared_intersections_and_independent_charts() {
    let mut m = fixture(
        &[
            [0., 0., 0.],
            [1., 0., 0.],
            [2., 0., 0.],
            [3., 0., 0.],
            [0., 2., 0.],
            [1., 2., 0.],
            [2., 2., 0.],
            [3., 2., 0.],
        ],
        &[
            vec![vec![0, 1, 5, 4]],
            vec![vec![1, 2, 6, 5]],
            vec![vec![2, 3, 7, 6]],
        ],
    );
    for (&id, f) in &mut m.faces {
        f.material = id.0 as u32;
        for uv in &mut f.corner_uvs {
            uv[0] += id.0 as f32;
        }
        for uv in m.game_attributes.uv1.get_mut(&id).unwrap() {
            uv[0] += 2. * id.0 as f32;
        }
    }
    for e in m.edges.values_mut() {
        e.seam = true;
        e.crease = 0.75;
    }
    let before = m.clone();
    let (p, out) = eval(
        &m,
        Operation::KnifePath {
            faces: m.faces.keys().copied().collect(),
            points: vec![[0., 0.4, 0.], [0.5, 1., 0.], [2.5, 1., 0.], [3., 1.6, 0.]],
        },
    );
    assert_eq!(m, before);
    assert_eq!(out.faces.len(), 6);
    assert!((area(&out) - 6.).abs() < 1e-6);
    assert_eq!(p.edge_roles["cut"].len(), 5);
    assert_eq!(p.vertex_roles["inserted"].len(), 6);
    for (&id, f) in &out.faces {
        let parent = p.provenance[&id][0];
        assert_eq!(f.material, m.faces[&parent].material);
        for (i, v) in f.vertices.iter().enumerate() {
            let q = out.vertices[v];
            assert!((f.corner_uvs[i][0] - (q[0] + parent.0 as f32)).abs() < 1e-5);
            assert!((f.corner_uvs[i][1] - q[1]).abs() < 1e-5);
            assert!(
                (out.game_attributes.uv1[&id][i][0] - (q[0] + 2. + 2. * parent.0 as f32)).abs()
                    < 1e-5
            );
            assert!((out.game_attributes.colors[&id][i][0] - (0.5 + q[0] * 0.05)).abs() < 1e-6);
        }
    }
    for (&id, e) in &out.edges {
        if p.edge_roles["cut"].contains(&id) {
            assert!(!e.seam);
            assert_eq!(e.crease, 0.);
        } else {
            assert!(e.seam);
            assert_eq!(e.crease, 0.75);
        }
    }
    for x in [1., 2.] {
        let vertices = out
            .vertices
            .iter()
            .filter(|(_, p)| p[0] == x && p[1] == 1.)
            .map(|(&id, _)| id)
            .collect::<Vec<_>>();
        assert_eq!(vertices.len(), 1);
        assert_eq!(
            out.faces
                .values()
                .filter(|f| f.vertices.contains(&vertices[0]))
                .count(),
            4
        );
    }
}
#[test]
fn noncoplanar_path_requires_bend_on_shared_edge_and_preserves_area() {
    let m = fixture(
        &[
            [0., 0., 0.],
            [1., 0., 0.],
            [1., 2., 0.],
            [0., 2., 0.],
            [1., 0., 1.],
            [1., 2., 1.],
        ],
        &[vec![vec![0, 1, 2, 3]], vec![vec![1, 4, 5, 2]]],
    );
    let faces = m.faces.keys().copied().collect::<Vec<_>>();
    let (p, out) = eval(
        &m,
        Operation::KnifePath {
            faces: faces.clone(),
            points: vec![[0., 1., 0.], [1., 1., 0.], [1., 1., 1.]],
        },
    );
    assert_eq!(out.faces.len(), 4);
    assert!((area(&out) - 4.).abs() < 1e-10);
    assert_eq!(p.edge_roles["cut"].len(), 2);
    let before = m.clone();
    assert!(
        plan(
            &m,
            &Operation::KnifePath {
                faces,
                points: vec![[0., 1., 0.], [1., 1., 1.]]
            }
        )
        .is_err()
    );
    assert_eq!(m, before);
}
#[test]
fn arbitrary_nonconvex_path_and_concave_polygon_split_without_fan_assumptions() {
    let m = fixture(
        &[
            [0., 0., 0.],
            [4., 0., 0.],
            [4., 4., 0.],
            [2., 2., 0.],
            [0., 4., 0.],
        ],
        &[vec![vec![0, 1, 2, 3, 4]]],
    );
    let (p, out) = eval(
        &m,
        Operation::KnifePath {
            faces: m.faces.keys().copied().collect(),
            points: vec![
                [0., 1., 0.],
                [1., 1.6, 0.],
                [1.6, 0.5, 0.],
                [2.5, 1.2, 0.],
                [4., 1., 0.],
            ],
        },
    );
    assert_eq!(out.faces.len(), 2);
    assert_eq!(p.edge_roles["cut"].len(), 4);
    assert!((area(&out) - 12.).abs() < 1e-6);
    assert!(out.faces.values().any(|f| f.vertices.len() >= 8));
}
#[test]
fn closed_contained_path_creates_inner_polygon_and_named_hole() {
    let m = fixture(
        &[[-2., -2., 0.], [2., -2., 0.], [2., 2., 0.], [-2., 2., 0.]],
        &[vec![vec![0, 1, 2, 3]]],
    );
    let (p, out) = eval(
        &m,
        Operation::KnifePath {
            faces: m.faces.keys().copied().collect(),
            points: vec![
                [-1., -1., 0.],
                [1., -1., 0.],
                [0.3, 0., 0.],
                [1., 1., 0.],
                [-1., 1., 0.],
                [-1., -1., 0.],
            ],
        },
    );
    assert_eq!(out.faces.len(), 2);
    assert_eq!(p.edge_roles["cut"].len(), 5);
    assert!((area(&out) - 16.).abs() < 1e-6);
    let ring = out
        .faces
        .values()
        .find(|f| !f.hole_starts.is_empty())
        .unwrap();
    assert_eq!(ring.hole_names, vec!["knife_hole_0"]);
    assert_eq!(ring.hole_starts, vec![4]);
}
#[test]
fn path_can_cross_a_face_repeatedly_and_support_existing_holes() {
    let m = fixture(
        &[
            [-3., -2., 0.],
            [3., -2., 0.],
            [3., 2., 0.],
            [-3., 2., 0.],
            [-1., -0.5, 0.],
            [-1., 0.5, 0.],
            [1., 0.5, 0.],
            [1., -0.5, 0.],
        ],
        &[vec![vec![0, 1, 2, 3], vec![4, 5, 6, 7]]],
    );
    let (_, out) = eval(
        &m,
        Operation::KnifePath {
            faces: m.faces.keys().copied().collect(),
            points: vec![
                [-3., 1., 0.],
                [-2., 1., 0.],
                [-2., -1., 0.],
                [2., -1., 0.],
                [2., 1., 0.],
                [3., 1., 0.],
            ],
        },
    );
    assert_eq!(out.faces.len(), 2);
    assert!((area(&out) - 22.).abs() < 1e-6);
    assert!(out.faces.values().any(|f| f.hole_names == vec!["hole1"]));
}
#[test]
fn boundary_samples_conform_unselected_neighbor_without_blending_its_chart() {
    let mut m = fixture(
        &[
            [0., 0., 0.],
            [1., 0., 0.],
            [2., 0., 0.],
            [0., 1., 0.],
            [1., 1., 0.],
            [2., 1., 0.],
        ],
        &[vec![vec![0, 1, 4, 3]], vec![vec![1, 2, 5, 4]]],
    );
    let faces = m.faces.keys().copied().collect::<Vec<_>>();
    let neighbor = faces[1];
    m.faces.get_mut(&neighbor).unwrap().corner_uvs =
        vec![[10., 11.], [12., 13.], [18., 19.], [16., 17.]];
    let (p, out) = eval(
        &m,
        Operation::KnifePath {
            faces: vec![faces[0]],
            points: vec![[0., 0.25, 0.], [1., 0.25, 0.]],
        },
    );
    assert_eq!(out.faces.len(), 3);
    assert_eq!(out.faces[&neighbor].vertices.len(), 5);
    assert_eq!(p.provenance[&neighbor], vec![neighbor]);
    let i = out.faces[&neighbor]
        .vertices
        .iter()
        .position(|v| out.vertices[v] == [1., 0.25, 0.])
        .unwrap();
    assert_eq!(out.faces[&neighbor].corner_uvs[i], [11.5, 12.5]);
    assert!((area(&out) - 2.).abs() < 1e-10);
    // Inserting a boundary corner may change ear clipping in this untouched face.
    // A nonaffine neighbor therefore cannot promise its original interior field.
    let mut bad = m.clone();
    bad.faces.get_mut(&neighbor).unwrap().corner_uvs[2] = [14., 15.];
    let before = bad.clone();
    assert!(
        plan(
            &bad,
            &Operation::KnifePath {
                faces: vec![faces[0]],
                points: vec![[0., 0.25, 0.], [1., 0.25, 0.]],
            }
        )
        .is_err()
    );
    assert_eq!(bad, before);
}
#[test]
fn invalid_paths_and_nonaffine_fields_are_rejected_atomically() {
    let m = fixture(
        &[[-2., -2., 0.], [2., -2., 0.], [2., 2., 0.], [-2., 2., 0.]],
        &[vec![vec![0, 1, 2, 3]]],
    );
    let faces = m.faces.keys().copied().collect::<Vec<_>>();
    let paths = vec![
        vec![[0., 0., 0.], [1., 0., 0.]],
        vec![[-2., 0., 0.], [3., 0., 0.]],
        vec![[-2., -2., 0.], [2., 0., 0.]],
        vec![[-2., -2., 0.], [2., -2., 0.]],
        vec![[-2., -1., 0.], [1., 1., 0.], [-1., 1., 0.], [2., -1., 0.]],
        vec![[-2., 0., 0.], [0., 0., 0.], [0., 0., 0.], [2., 0., 0.]],
        vec![[-2., 0., 0.], [0., 0., 0.], [0., 0., 1.]],
    ];
    for points in paths {
        let before = m.clone();
        assert!(
            plan(
                &m,
                &Operation::KnifePath {
                    faces: faces.clone(),
                    points
                }
            )
            .is_err()
        );
        assert_eq!(m, before);
    }
    let mut bad = m.clone();
    bad.faces.get_mut(&faces[0]).unwrap().corner_uvs[0][0] += 0.1;
    let before = bad.clone();
    assert!(
        plan(
            &bad,
            &Operation::KnifePath {
                faces,
                points: vec![[-2., 0., 0.], [2., 0., 0.]]
            }
        )
        .is_err()
    );
    assert_eq!(bad, before);
}
