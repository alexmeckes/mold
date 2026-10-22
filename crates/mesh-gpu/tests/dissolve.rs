use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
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
fn actual_gpu_executes_all_dissolve_selections_and_holed_union() {
    let ctx = GpuContext::new().unwrap();
    let gpu = GpuModelExecutor::new(&ctx).unwrap();
    eprintln!(
        "dissolve actual GPU adapter: {:?}; backend: {}",
        ctx.adapter_info(),
        gpu.backend_name()
    );
    let (_, base) = eval(
        &PolyMesh::default(),
        Operation::Primitive(Primitive::Plane { size: [2.; 2] }),
    );
    let edge = *base.edges.keys().next().unwrap();
    let (p, mut split) = eval(
        &base,
        Operation::SplitEdges {
            edges: vec![edge],
            fractions: vec![0.25, 0.5],
        },
    );
    for (&id, f) in &split.faces {
        split.game_attributes.uv1.insert(id, f.corner_uvs.clone());
        split
            .game_attributes
            .colors
            .insert(id, vec![[0.2, 0.4, 0.6, 1.]; f.vertices.len()]);
    }
    let p = plan(
        &split,
        &Operation::DissolveVertices {
            vertices: p.vertex_roles["inserted"].clone(),
        },
    )
    .unwrap();
    let actual = gpu.execute(&ctx, &p).unwrap();
    assert_eq!(actual, evaluate_reference(&p).unwrap());
    assert_eq!(actual.vertices, base.vertices);
    assert_eq!(area(&actual), 4.);
    for edges in [true, false] {
        let (grid, m) = eval(
            &base,
            Operation::SubdivideFaces {
                faces: base.faces.keys().copied().collect(),
                segments: 3,
            },
        );
        let op = if edges {
            Operation::DissolveEdgesRegion {
                edges: grid.edge_roles["interior"].clone(),
            }
        } else {
            Operation::DissolveFaces {
                faces: grid.output_roles["faces"].clone(),
            }
        };
        let p = plan(&m, &op).unwrap();
        let actual = gpu.execute(&ctx, &p).unwrap();
        assert_eq!(actual, evaluate_reference(&p).unwrap());
        assert_eq!(actual.faces.len(), 1);
        assert!((area(&actual) - 4.).abs() < 1e-6);
    }
    let ring = fixture(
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
    let p = plan(
        &ring,
        &Operation::DissolveFaces {
            faces: ring.faces.keys().copied().collect(),
        },
    )
    .unwrap();
    let actual = gpu.execute(&ctx, &p).unwrap();
    assert_eq!(actual, evaluate_reference(&p).unwrap());
    assert_eq!(area(&actual), 12.);
    assert_eq!(actual.faces.values().next().unwrap().hole_starts, vec![4]);
}
