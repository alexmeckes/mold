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
#[test]
fn actual_gpu_executes_bent_multiface_folded_and_closed_concave_knife_paths() {
    let ctx = GpuContext::new().unwrap();
    let gpu = GpuModelExecutor::new(&ctx).unwrap();
    eprintln!(
        "knife path actual GPU adapter: {:?}; backend: {}",
        ctx.adapter_info(),
        gpu.backend_name()
    );
    let mut strip = fixture(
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
    for (&id, f) in &mut strip.faces {
        f.material = id.0 as u32;
        for uv in &mut f.corner_uvs {
            uv[0] += id.0 as f32;
        }
    }
    for e in strip.edges.values_mut() {
        e.seam = true;
        e.crease = 0.5;
    }
    let folded = fixture(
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
    let plane = fixture(
        &[[-2., -2., 0.], [2., -2., 0.], [2., 2., 0.], [-2., 2., 0.]],
        &[vec![vec![0, 1, 2, 3]]],
    );
    let holed = fixture(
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
    for (m, points, expected_area, expected_faces, cut_edges) in [
        (
            strip,
            vec![[0., 0.4, 0.], [0.5, 1., 0.], [2.5, 1., 0.], [3., 1.6, 0.]],
            6.,
            6,
            5,
        ),
        (
            folded,
            vec![[0., 1., 0.], [1., 1., 0.], [1., 1., 1.]],
            4.,
            4,
            2,
        ),
        (
            plane,
            vec![
                [-1., -1., 0.],
                [1., -1., 0.],
                [0.3, 0., 0.],
                [1., 1., 0.],
                [-1., 1., 0.],
                [-1., -1., 0.],
            ],
            16.,
            2,
            5,
        ),
        (
            holed,
            vec![
                [-3., 1., 0.],
                [-2., 1., 0.],
                [-2., -1., 0.],
                [2., -1., 0.],
                [2., 1., 0.],
                [3., 1., 0.],
            ],
            22.,
            2,
            5,
        ),
    ] {
        let p = plan(
            &m,
            &Operation::KnifePath {
                faces: m.faces.keys().copied().collect(),
                points,
            },
        )
        .unwrap();
        let actual = gpu.execute(&ctx, &p).unwrap();
        assert_eq!(actual, evaluate_reference(&p).unwrap());
        assert_eq!(actual.faces.len(), expected_faces);
        assert!((area(&actual) - expected_area).abs() < 1e-6);
        assert_eq!(p.edge_roles["cut"].len(), cut_edges);
        validate(&actual).unwrap();
        for (&id, f) in &actual.faces {
            let parent = p.provenance[&id][0];
            assert_eq!(f.material, m.faces[&parent].material);
            assert_eq!(actual.game_attributes.uv1[&id].len(), f.vertices.len());
            assert_eq!(actual.game_attributes.colors[&id].len(), f.vertices.len());
        }
    }
}
