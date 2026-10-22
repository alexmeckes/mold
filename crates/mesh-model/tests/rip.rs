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
fn grid(columns: usize, rows: usize) -> PolyMesh {
    let points = (0..=rows)
        .flat_map(|y| (0..=columns).map(move |x| [x as f32, y as f32, 0.]))
        .collect::<Vec<_>>();
    let faces = (0..rows)
        .flat_map(|y| {
            (0..columns).map(move |x| {
                let a = y * (columns + 1) + x;
                vec![vec![a, a + 1, a + columns + 2, a + columns + 1]]
            })
        })
        .collect::<Vec<_>>();
    fixture(&points, &faces)
}
fn edge(m: &PolyMesh, a: [f32; 3], b: [f32; 3]) -> EdgeId {
    *m.edges
        .iter()
        .find(|(_, e)| {
            let p = e.vertices.map(|v| m.vertices[&v]);
            p == [a, b] || p == [b, a]
        })
        .unwrap()
        .0
}
fn upper(m: &PolyMesh, y: f32) -> Vec<FaceId> {
    m.faces
        .iter()
        .filter(|(_, f)| f.vertices.iter().all(|v| m.vertices[v][1] >= y))
        .map(|(&id, _)| id)
        .collect()
}
fn assert_charts(source: &PolyMesh, out: &PolyMesh) {
    for (&id, f) in &source.faces {
        let g = &out.faces[&id];
        assert_eq!(f.corner_uvs, g.corner_uvs);
        assert_eq!(f.material, g.material);
        assert_eq!(f.shading, g.shading);
        assert_eq!(f.hole_starts, g.hole_starts);
        assert_eq!(f.hole_names, g.hole_names);
        assert_eq!(f.quad_diagonal, g.quad_diagonal);
        assert_eq!(
            source.game_attributes.uv1[&id],
            out.game_attributes.uv1[&id]
        );
        assert_eq!(
            source.game_attributes.colors[&id],
            out.game_attributes.colors[&id]
        );
    }
}
#[test]
fn boundary_to_boundary_edge_rip_preserves_fans_charts_unaffected_ids_and_edge_policies() {
    let mut m = grid(2, 2);
    for (&id, f) in &mut m.faces {
        f.material = id.0 as u32;
        for uv in &mut f.corner_uvs {
            uv[0] += id.0 as f32;
        }
    }
    for e in m.edges.values_mut() {
        e.seam = true;
        e.crease = 0.625;
    }
    let selected = vec![
        edge(&m, [0., 1., 0.], [1., 1., 0.]),
        edge(&m, [1., 1., 0.], [2., 1., 0.]),
    ];
    let side = upper(&m, 1.);
    let before = m.clone();
    let (p, out) = eval(
        &m,
        Operation::RipEdges {
            edges: selected.clone(),
            side_faces: side.clone(),
            offset: [0., 0.2, 0.],
        },
    );
    assert_eq!(m, before);
    assert_eq!(out.faces.len(), 4);
    assert_eq!(out.vertices.len(), 12);
    assert_eq!(p.vertex_roles["duplicated"].len(), 3);
    assert_eq!(p.edge_roles["ripped"].len(), 2);
    assert_eq!(p.edge_roles["retained"], selected);
    assert!((area(&out) - 3.6).abs() < 1e-6);
    assert_eq!(p.output_roles["faces"], side);
    assert_charts(&m, &out);
    for (&v, &position) in &m.vertices {
        assert_eq!(out.vertices[&v], position);
    }
    for id in p.vertex_roles["duplicated"].iter() {
        assert!((out.vertices[id][1] - 1.2).abs() < 1e-6);
    }
    for (&id, f) in &m.faces {
        if !side.contains(&id) {
            assert_eq!(out.faces[&id], *f);
        } else {
            assert_eq!(p.provenance[&id], vec![id]);
        }
    }
    assert!(out.edges.values().all(|e| e.seam && e.crease == 0.625));
    for (&id, e) in &m.edges {
        if out.edges.contains_key(&id) {
            assert_eq!(out.edges[&id], *e);
        }
    }
}
#[test]
fn interior_three_edge_slit_keeps_both_tips_welded_and_duplicates_only_internal_chain_vertices() {
    let m = grid(5, 2);
    let selected = (1..4)
        .map(|x| edge(&m, [x as f32, 1., 0.], [(x + 1) as f32, 1., 0.]))
        .collect::<Vec<_>>();
    let (p, out) = eval(
        &m,
        Operation::RipEdges {
            edges: selected,
            side_faces: upper(&m, 1.),
            offset: [0., 0.2, 0.],
        },
    );
    assert_eq!(out.vertices.len(), m.vertices.len() + 2);
    assert_eq!(out.faces.len(), m.faces.len());
    assert_eq!(p.edge_roles["ripped"].len(), 3);
    assert_eq!(p.vertex_roles["retained"].len(), 2);
    assert!((area(&out) - 9.6).abs() < 1e-6);
    for point in [[1., 1., 0.], [4., 1., 0.]] {
        let v = *m.vertices.iter().find(|(_, p)| **p == point).unwrap().0;
        assert_eq!(
            out.faces
                .values()
                .filter(|f| f.vertices.contains(&v))
                .count(),
            4
        );
        assert!(!p.vertex_roles["retained"].contains(&v));
    }
    assert_charts(&m, &out);
}
#[test]
fn vertex_rip_separates_one_explicit_fan_with_unsplit_interior_neighbor_tips() {
    let m = grid(3, 3);
    let side = *m.faces.keys().nth(4).unwrap();
    let center = *m
        .vertices
        .iter()
        .find(|(_, p)| **p == [1., 1., 0.])
        .unwrap()
        .0;
    let (p, out) = eval(
        &m,
        Operation::RipVertices {
            vertices: vec![center],
            side_faces: vec![side],
            offset: [0.2, 0.2, 0.],
        },
    );
    assert_eq!(out.vertices.len(), 17);
    assert_eq!(out.faces.len(), 9);
    assert_eq!(p.output_roles["faces"], vec![side]);
    assert_eq!(p.edge_roles["ripped"].len(), 2);
    assert_eq!(
        out.vertices[&p.vertex_roles["duplicated"][0]],
        [1.2, 1.2, 0.]
    );
    assert!((area(&out) - 8.8).abs() < 1e-6);
    assert_eq!(
        out.faces
            .values()
            .filter(|f| f.vertices.contains(&center))
            .count(),
        3
    );
    assert_charts(&m, &out);
}
#[test]
fn closed_loop_detaches_existing_patch_without_duplicating_faces() {
    let m = grid(3, 3);
    let center = *m
        .faces
        .iter()
        .find(|(_, f)| {
            f.vertices.iter().all(|v| {
                let p = m.vertices[v];
                (1. ..=2.).contains(&p[0]) && (1. ..=2.).contains(&p[1])
            })
        })
        .unwrap()
        .0;
    let ring = m.faces[&center].vertices.clone();
    let selected = (0..4)
        .map(|i| edge(&m, m.vertices[&ring[i]], m.vertices[&ring[(i + 1) % 4]]))
        .collect();
    let (p, out) = eval(
        &m,
        Operation::RipEdges {
            edges: selected,
            side_faces: vec![center],
            offset: [0., 0., 0.5],
        },
    );
    assert_eq!(out.faces.len(), 9);
    assert_eq!(out.vertices.len(), 20);
    assert_eq!(p.edge_roles["ripped"].len(), 4);
    assert_eq!(area(&out), 9.);
    assert!(
        out.faces[&center]
            .vertices
            .iter()
            .all(|v| out.vertices[v][2] == 0.5)
    );
    for (&id, f) in &m.faces {
        if id != center {
            assert_eq!(out.faces[&id], *f);
        }
    }
    assert_charts(&m, &out);
}
#[test]
fn explicit_quad_diagonal_survives_a_partial_offplane_rip() {
    let mut m = grid(3, 3);
    let side = *m.faces.keys().nth(4).unwrap();
    m.faces.get_mut(&side).unwrap().quad_diagonal = Some(QuadDiagonal::OneThree);
    let center = *m
        .vertices
        .iter()
        .find(|(_, p)| **p == [1., 1., 0.])
        .unwrap()
        .0;
    let (_, out) = eval(
        &m,
        Operation::RipVertices {
            vertices: vec![center],
            side_faces: vec![side],
            offset: [0., 0., 0.1],
        },
    );
    assert_eq!(out.faces[&side].quad_diagonal, Some(QuadDiagonal::OneThree));
    assert_charts(&m, &out);
}
#[test]
fn wrong_fans_implicit_tears_disconnected_chains_collisions_and_invalid_parameters_reject_atomically()
 {
    let m = grid(3, 3);
    let center = *m
        .vertices
        .iter()
        .find(|(_, p)| **p == [1., 1., 0.])
        .unwrap()
        .0;
    let side = upper(&m, 1.);
    let first = edge(&m, [0., 1., 0.], [1., 1., 0.]);
    let valid = vec![
        first,
        edge(&m, [1., 1., 0.], [2., 1., 0.]),
        edge(&m, [2., 1., 0.], [3., 1., 0.]),
    ];
    let operations = vec![
        Operation::RipEdges {
            edges: valid.clone(),
            side_faces: side.clone(),
            offset: [0.; 3],
        },
        Operation::RipEdges {
            edges: valid.clone(),
            side_faces: side.clone(),
            offset: [0., -0.2, 0.],
        },
        Operation::RipEdges {
            edges: valid.clone(),
            side_faces: side.clone(),
            offset: [0., 3., 0.],
        },
        Operation::RipEdges {
            edges: vec![first, edge(&m, [1., 1., 0.], [2., 1., 0.])],
            side_faces: vec![*m.faces.keys().nth(3).unwrap()],
            offset: [0., 0.2, 0.],
        },
        Operation::RipEdges {
            edges: vec![first, edge(&m, [2., 1., 0.], [3., 1., 0.])],
            side_faces: side.clone(),
            offset: [0., 0.2, 0.],
        },
        Operation::RipVertices {
            vertices: vec![center],
            side_faces: m.faces.keys().copied().collect(),
            offset: [0.1, 0., 0.],
        },
        Operation::RipVertices {
            vertices: vec![center],
            side_faces: vec![*m.faces.keys().nth(4).unwrap()],
            offset: [0., 0., 0.1],
        },
        Operation::RipVertices {
            vertices: vec![center, center],
            side_faces: side.clone(),
            offset: [0.1, 0., 0.],
        },
        Operation::RipVertices {
            vertices: vec![VertexId(u64::MAX)],
            side_faces: side.clone(),
            offset: [0.1, 0., 0.],
        },
        Operation::RipVertices {
            vertices: vec![center],
            side_faces: side,
            offset: [f32::NAN, 0., 0.],
        },
    ];
    for op in operations {
        let before = m.clone();
        assert!(plan(&m, &op).is_err(), "unexpected success: {op:?}");
        assert_eq!(m, before);
    }
}
#[test]
fn boundary_middle_fan_and_invalid_source_are_rejected() {
    let fan = fixture(
        &[
            [0., 0., 0.],
            [1., 0., 0.],
            [1., 1., 0.],
            [0., 1., 0.],
            [-1., 0., 0.],
        ],
        &[
            vec![vec![0, 1, 2]],
            vec![vec![0, 2, 3]],
            vec![vec![0, 3, 4]],
        ],
    );
    let middle = *fan.faces.keys().nth(1).unwrap();
    assert!(
        plan(
            &fan,
            &Operation::RipVertices {
                vertices: vec![VertexId(1)],
                side_faces: vec![middle],
                offset: [0., 0., 0.1]
            }
        )
        .is_err()
    );
    let mut invalid = grid(2, 2);
    let id = *invalid.edges.keys().next().unwrap();
    let v = invalid.edges[&id].vertices[0];
    invalid.edges.get_mut(&id).unwrap().vertices = [v, v];
    assert!(
        plan(
            &invalid,
            &Operation::RipVertices {
                vertices: vec![v],
                side_faces: vec![*invalid.faces.keys().next().unwrap()],
                offset: [0., 0., 0.1]
            }
        )
        .is_err()
    );
}
#[test]
fn valid_selected_vertex_fan_rejects_when_unsplit_boundary_tips_would_pinch() {
    let source = fixture(
        &[
            [0., 0., 0.],
            [-1., -1., 0.],
            [1., -1., 0.],
            [1., 1., 0.],
            [-1., 1., 0.],
        ],
        &[
            vec![vec![0, 1, 2]],
            vec![vec![0, 2, 3]],
            vec![vec![0, 3, 4]],
            vec![vec![0, 4, 1]],
        ],
    );
    // The center's chosen single triangle and retained three-triangle fan are
    // individually connected. The two unsplit outer tips are boundary vertices:
    // losing their shared radial edges would instead disconnect their own fans.
    let side = *source.faces.keys().nth(1).unwrap();
    let before = source.clone();
    let error = plan(
        &source,
        &Operation::RipVertices {
            vertices: vec![VertexId(1)],
            side_faces: vec![side],
            offset: [0.2, 0., 0.],
        },
    )
    .unwrap_err();
    assert!(
        error
            .to_string()
            .contains("connected manifold vertex fans with zero or two boundary edges"),
        "{error}"
    );
    assert_eq!(source, before);
}
