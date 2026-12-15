use mesh_model::*;
use std::collections::BTreeMap;
fn eval(m: &PolyMesh, op: Operation) -> (OperationPlan, PolyMesh) {
    let p = plan(m, &op).unwrap();
    let out = evaluate_reference(&p).unwrap();
    (p, out)
}
fn fixture(points: &[[f32; 3]], rings: &[Vec<Vec<usize>>]) -> PolyMesh {
    let mesh = fixture_unvalidated(points, rings);
    validate(&mesh).unwrap();
    mesh
}
fn fixture_unvalidated(points: &[[f32; 3]], rings: &[Vec<Vec<usize>>]) -> PolyMesh {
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

fn square() -> PolyMesh {
    fixture(
        &[[0., 0., 0.], [2., 0., 0.], [2., 2., 0.], [0., 2., 0.]],
        &[vec![vec![0, 1, 2, 3]]],
    )
}
fn grid(n: usize) -> PolyMesh {
    let points = (0..=n)
        .flat_map(|y| (0..=n).map(move |x| [x as f32, y as f32, 0.]))
        .collect::<Vec<_>>();
    let rings = (0..n)
        .flat_map(|y| {
            (0..n).map(move |x| {
                let a = y * (n + 1) + x;
                vec![vec![a, a + 1, a + n + 2, a + n + 1]]
            })
        })
        .collect::<Vec<_>>();
    fixture(&points, &rings)
}
fn knife(m: &PolyMesh, points: Vec<[f32; 3]>) -> Operation {
    Operation::KnifeVertexPath {
        faces: m.faces.keys().copied().collect(),
        points,
    }
}
#[test]
fn exact_vertex_endpoints_reuse_ids_without_inserting_coincident_vertices() {
    let m = square();
    for points in [
        vec![[0., 0., 0.], [2., 2., 0.]],
        vec![[0., 0., 0.], [2., 1., 0.]],
    ] {
        let before = m.clone();
        let (p, out) = eval(&m, knife(&m, points));
        assert_eq!(m, before);
        assert_eq!(out.faces.len(), 2);
        assert_eq!(p.edge_roles["cut"].len(), 1);
        assert!(p.vertex_roles["reused"].contains(&VertexId(1)));
        assert!(!p.vertex_roles["inserted"].contains(&VertexId(1)));
        assert_eq!(
            out.vertices
                .values()
                .filter(|&&p| p == [0., 0., 0.])
                .count(),
            1
        );
        assert!((area(&out) - 4.).abs() < 1e-6);
        validate(&out).unwrap();
    }
}
#[test]
fn exact_pass_through_shared_vertex_keeps_independent_face_fields_and_edges() {
    let mut m = grid(2);
    for (&id, f) in &mut m.faces {
        f.material = id.0 as u32;
        for uv in &mut f.corner_uvs {
            uv[0] += id.0 as f32;
        }
        for uv in m.game_attributes.uv1.get_mut(&id).unwrap() {
            uv[0] += 2. * id.0 as f32;
        }
    }
    for edge in m.edges.values_mut() {
        edge.seam = true;
        edge.crease = 0.75;
    }
    let (p, out) = eval(&m, knife(&m, vec![[0., 0., 0.], [2., 2., 0.]]));
    assert_eq!(out.faces.len(), 6);
    assert_eq!(out.vertices, m.vertices);
    assert!(p.vertex_roles["inserted"].is_empty());
    assert_eq!(
        p.vertex_roles["reused"],
        vec![VertexId(1), VertexId(5), VertexId(9)]
    );
    assert_eq!(p.edge_roles["cut"].len(), 2);
    assert_eq!(p.output_roles["cut_faces"].len(), 4);
    assert!((area(&out) - 4.).abs() < 1e-10);
    for (&id, f) in &out.faces {
        let parent = p.provenance.get(&id).map_or(id, |p| p[0]);
        assert_eq!(f.material, m.faces[&parent].material);
        for (i, v) in f.vertices.iter().enumerate() {
            let j = m.faces[&parent]
                .vertices
                .iter()
                .position(|w| w == v)
                .unwrap();
            assert_eq!(f.corner_uvs[i], m.faces[&parent].corner_uvs[j]);
            assert_eq!(
                out.game_attributes.uv1[&id][i],
                m.game_attributes.uv1[&parent][j]
            );
            assert_eq!(
                out.game_attributes.colors[&id][i],
                m.game_attributes.colors[&parent][j]
            );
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
    validate(&out).unwrap();
}
#[test]
fn connect_vertex_path_supports_closed_paths_and_interior_source_endpoints() {
    let m = grid(2);
    let (p, out) = eval(
        &m,
        Operation::ConnectVertexPath {
            faces: m.faces.keys().copied().collect(),
            vertices: vec![
                VertexId(2),
                VertexId(6),
                VertexId(8),
                VertexId(4),
                VertexId(2),
            ],
        },
    );
    assert_eq!(out.faces.len(), 8);
    assert_eq!(out.vertices, m.vertices);
    assert_eq!(p.edge_roles["cut"].len(), 4);
    assert!((area(&out) - 4.).abs() < 1e-10);
    let m = grid(3);
    let (p, out) = eval(
        &m,
        Operation::ConnectVertexPath {
            faces: m.faces.keys().copied().collect(),
            vertices: vec![VertexId(6), VertexId(11)],
        },
    );
    assert_eq!(out.faces.len(), 10);
    assert_eq!(p.vertex_roles["reused"], vec![VertexId(6), VertexId(11)]);
    assert_eq!(out.vertices, m.vertices);
    assert!((area(&out) - 9.).abs() < 1e-10);
}
#[test]
fn connect_explicit_shared_vertex_allows_noncoplanar_turns() {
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
        Operation::ConnectVertexPath {
            faces: faces.clone(),
            vertices: vec![VertexId(4), VertexId(2), VertexId(6)],
        },
    );
    assert_eq!(out.faces.len(), 4);
    assert_eq!(out.vertices, m.vertices);
    assert_eq!(p.edge_roles["cut"].len(), 2);
    assert!((area(&out) - 4.).abs() < 1e-10);
    let before = m.clone();
    assert!(
        plan(
            &m,
            &Operation::ConnectVertexPath {
                faces,
                vertices: vec![VertexId(4), VertexId(6)]
            }
        )
        .is_err()
    );
    assert_eq!(m, before);
}
#[test]
fn near_vertex_overlap_branch_and_tangent_paths_reject_atomically() {
    let m = square();
    for points in [
        vec![[1e-9, 0., 0.], [2., 1., 0.]],
        vec![[-1e-12, -1e-12, 0.], [2., 2., 0.]],
        vec![[0., 0., 0.], [2., 0., 0.]],
        vec![
            [0., 0., 0.],
            [1., 1., 0.],
            [2., 2., 0.],
            [1., 1., 0.],
            [0., 2., 0.],
        ],
    ] {
        let before = m.clone();
        assert!(plan(&m, &knife(&m, points)).is_err());
        assert_eq!(m, before);
    }
    let concave = fixture(
        &[
            [0., 0., 0.],
            [4., 0., 0.],
            [4., 4., 0.],
            [2., 2., 0.],
            [0., 4., 0.],
        ],
        &[vec![vec![0, 1, 2, 3, 4]]],
    );
    let before = concave.clone();
    assert!(plan(&concave, &knife(&concave, vec![[0., 2., 0.], [4., 2., 0.]])).is_err());
    assert_eq!(concave, before);
    for vertices in [
        vec![VertexId(1), VertexId(2)],
        vec![VertexId(1), VertexId(3), VertexId(1), VertexId(4)],
        vec![VertexId(1), VertexId(999)],
    ] {
        let before = m.clone();
        assert!(
            plan(
                &m,
                &Operation::ConnectVertexPath {
                    faces: m.faces.keys().copied().collect(),
                    vertices
                }
            )
            .is_err()
        );
        assert_eq!(m, before);
    }
}

#[test]
fn coincident_vertices_from_disconnected_faces_are_not_welded() {
    let m = fixture_unvalidated(
        &[
            [0., 0., 0.],
            [1., 0., 0.],
            [1., 1., 0.],
            [0., 1., 0.],
            [1., 1., 0.],
            [2., 1., 0.],
            [2., 2., 0.],
            [1., 2., 0.],
        ],
        &[vec![vec![0, 1, 2, 3]], vec![vec![4, 5, 6, 7]]],
    );
    // Coincident disconnected surfaces are already rejected by source validation.
    assert!(validate(&m).is_err());
    let before = m.clone();
    assert!(plan(&m, &knife(&m, vec![[0., 0., 0.], [2., 2., 0.]])).is_err());
    assert_eq!(m, before);
}
