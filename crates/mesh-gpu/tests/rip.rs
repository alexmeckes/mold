use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
use mesh_model::*;
use std::collections::BTreeMap;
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
fn actual_gpu_executes_local_boundary_interior_vertex_and_closed_loop_rips() {
    let ctx = GpuContext::new().unwrap();
    let gpu = GpuModelExecutor::new(&ctx).unwrap();
    eprintln!(
        "rip actual GPU adapter: {:?}; backend: {}",
        ctx.adapter_info(),
        gpu.backend_name()
    );
    for case in 0..4 {
        let mut source = match case {
            0 => grid(2, 2),
            1 => grid(5, 2),
            _ => grid(3, 3),
        };
        for (&id, f) in &mut source.faces {
            f.material = id.0 as u32;
            for uv in &mut f.corner_uvs {
                uv[0] += id.0 as f32;
            }
        }
        for e in source.edges.values_mut() {
            e.seam = true;
            e.crease = 0.625;
        }
        let (operation, expected_vertices, expected_area, expected_edges) = match case {
            0 => (
                Operation::RipEdges {
                    edges: (0..2)
                        .map(|x| edge(&source, [x as f32, 1., 0.], [(x + 1) as f32, 1., 0.]))
                        .collect(),
                    side_faces: upper(&source, 1.),
                    offset: [0., 0.2, 0.],
                },
                3,
                3.6,
                2,
            ),
            1 => (
                Operation::RipEdges {
                    edges: (1..4)
                        .map(|x| edge(&source, [x as f32, 1., 0.], [(x + 1) as f32, 1., 0.]))
                        .collect(),
                    side_faces: upper(&source, 1.),
                    offset: [0., 0.2, 0.],
                },
                2,
                9.6,
                3,
            ),
            2 => {
                let center = *source
                    .vertices
                    .iter()
                    .find(|(_, p)| **p == [1., 1., 0.])
                    .unwrap()
                    .0;
                (
                    Operation::RipVertices {
                        vertices: vec![center],
                        side_faces: vec![*source.faces.keys().nth(4).unwrap()],
                        offset: [0.2, 0.2, 0.],
                    },
                    1,
                    8.8,
                    2,
                )
            }
            _ => {
                let face = *source.faces.keys().nth(4).unwrap();
                let ring = &source.faces[&face].vertices;
                (
                    Operation::RipEdges {
                        edges: (0..4)
                            .map(|i| {
                                edge(
                                    &source,
                                    source.vertices[&ring[i]],
                                    source.vertices[&ring[(i + 1) % 4]],
                                )
                            })
                            .collect(),
                        side_faces: vec![face],
                        offset: [0., 0., 0.5],
                    },
                    4,
                    9.,
                    4,
                )
            }
        };
        let p = plan(&source, &operation).unwrap();
        let expected = evaluate_reference(&p).unwrap();
        let actual = gpu.execute(&ctx, &p).unwrap();
        assert_eq!(actual, expected);
        assert_eq!(actual.faces.len(), source.faces.len());
        assert_eq!(
            actual.vertices.len(),
            source.vertices.len() + expected_vertices
        );
        assert_eq!(p.edge_roles["ripped"].len(), expected_edges);
        assert!((area(&actual) - expected_area).abs() < 1e-6);
        assert_charts(&source, &actual);
        assert!(actual.edges.values().all(|e| e.seam && e.crease == 0.625));
        validate(&actual).unwrap();
    }
}
