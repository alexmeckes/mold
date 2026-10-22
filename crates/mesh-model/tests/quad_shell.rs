use mesh_model::quad_shell::*;
use mesh_model::variable_shell::{ShellPlacement, VertexThicknessWeight};
use mesh_model::*;
use std::collections::{BTreeMap, BTreeSet};

fn fixture(points: &[[f32; 3]], faces: &[Vec<usize>]) -> PolyMesh {
    let mut m = PolyMesh::default();
    for (i, &p) in points.iter().enumerate() {
        m.vertices.insert(VertexId(i as u64 + 1), p);
    }
    m.next_id = points.len() as u64 + 1;
    for corners in faces {
        let id = FaceId(m.next_id);
        m.next_id += 1;
        m.faces.insert(
            id,
            PolyFace {
                vertices: corners.iter().map(|&i| VertexId(i as u64 + 1)).collect(),
                corner_uvs: (0..corners.len())
                    .map(|i| [i as f32, (i % 2) as f32])
                    .collect(),
                material: 7,
                shading: FaceShading::Smooth,
                quad_diagonal: None,
                hole_starts: vec![],
                hole_names: vec![],
            },
        );
    }
    edges(&mut m);
    m
}
fn edges(m: &mut PolyMesh) {
    m.edges.clear();
    let mut pairs = BTreeSet::new();
    for f in m.faces.values() {
        for (i, j) in f.boundary_corner_pairs().unwrap() {
            let mut pair = [f.vertices[i], f.vertices[j]];
            pair.sort();
            pairs.insert(pair);
        }
    }
    for pair in pairs {
        let id = EdgeId(m.next_id);
        m.next_id += 1;
        m.edges.insert(
            id,
            PolyEdge {
                vertices: pair,
                seam: true,
                crease: 0.625,
            },
        );
    }
}
fn plane() -> PolyMesh {
    fixture(
        &[[-2., -1., 0.], [2., -1., 0.], [2., 1., 0.], [-2., 1., 0.]],
        &[vec![0, 1, 2, 3]],
    )
}
fn params(placement: ShellPlacement) -> QuadShellParams {
    QuadShellParams {
        thickness: 0.25,
        placement,
        weights: vec![],
    }
}
fn shell(source: &PolyMesh, params: QuadShellParams) -> (OperationPlan, PolyMesh) {
    let before = source.clone();
    let p = plan(
        source,
        &Operation::QuadShell {
            faces: source.faces.keys().copied().collect(),
            params,
        },
    )
    .unwrap();
    assert_eq!(*source, before);
    let out = evaluate_reference(&p).unwrap();
    validate(&out).unwrap();
    let mut counts = BTreeMap::<[VertexId; 2], (usize, i32)>::new();
    for id in &p.output_roles["faces"] {
        let f = &out.faces[id];
        for (i, j) in f.boundary_corner_pairs().unwrap() {
            let mut pair = [f.vertices[i], f.vertices[j]];
            let direction = if pair[0] < pair[1] { 1 } else { -1 };
            pair.sort();
            let value = counts.entry(pair).or_default();
            value.0 += 1;
            value.1 += direction;
        }
    }
    assert!(counts.values().all(|&v| v == (2, 0)));
    (p, out)
}
fn volume(m: &PolyMesh) -> f64 {
    let t = triangulate(m).unwrap();
    t.mesh
        .triangles
        .iter()
        .map(|tri| {
            let [a, b, c] = tri.map(|i| t.mesh.positions[i as usize].map(f64::from));
            (a[0] * (b[1] * c[2] - b[2] * c[1])
                + a[1] * (b[2] * c[0] - b[0] * c[2])
                + a[2] * (b[0] * c[1] - b[1] * c[0]))
                / 6.
        })
        .sum()
}
#[test]
fn logical_quad_skins_rims_thickness_fields_and_volume() {
    let mut source = plane();
    let parent = *source.faces.keys().next().unwrap();
    source.faces.get_mut(&parent).unwrap().quad_diagonal = Some(QuadDiagonal::OneThree);
    source
        .game_attributes
        .uv1
        .insert(parent, vec![[0., 3.], [1., 4.], [2., 5.], [3., 6.]]);
    source.game_attributes.colors.insert(
        parent,
        vec![
            [0., 0., 0., 1.],
            [1., 0., 0., 1.],
            [1., 1., 0., 1.],
            [0., 1., 0., 1.],
        ],
    );
    for placement in [
        ShellPlacement::Inward,
        ShellPlacement::Outward,
        ShellPlacement::Centered,
    ] {
        let weights = source
            .vertices
            .iter()
            .map(|(&vertex, p)| VertexThicknessWeight {
                vertex,
                weight: if p[0] < 0. { 1. } else { 3. },
            })
            .collect();
        let (p, out) = shell(
            &source,
            QuadShellParams {
                weights,
                ..params(placement)
            },
        );
        assert_eq!(p.output_roles["front"].len(), 1);
        assert_eq!(p.output_roles["back"].len(), 1);
        assert_eq!(p.output_roles["rim"].len(), 4);
        assert_eq!(out.faces.len(), 6);
        assert!(
            out.faces
                .values()
                .all(|f| f.vertices.len() == 4 && f.quad_diagonal.is_some())
        );
        assert!((volume(&out) - 4.).abs() < 1e-6);
        let roots = p.vertex_roles["back"]
            .iter()
            .copied()
            .zip(p.vertex_roles["front"].iter().copied())
            .collect::<BTreeMap<_, _>>();
        for (&a, &b) in p.vertex_roles["front"].iter().zip(&p.vertex_roles["back"]) {
            let expected = if source.vertices[&a][0] < 0. {
                0.25
            } else {
                0.75
            };
            assert!((out.vertices[&a][2] - out.vertices[&b][2] - expected).abs() < 1e-6);
        }
        for role in ["front", "back", "rim"] {
            for id in &p.output_roles[role] {
                let f = &out.faces[id];
                assert_eq!(p.provenance[id], vec![parent]);
                assert_eq!(f.material, 7);
                if role != "rim" {
                    assert_eq!(f.shading, FaceShading::Smooth);
                }
                for (i, v) in f.vertices.iter().enumerate() {
                    let root = roots.get(v).unwrap_or(v);
                    let j = source.faces[&parent]
                        .vertices
                        .iter()
                        .position(|x| x == root)
                        .unwrap();
                    assert_eq!(
                        out.game_attributes.colors[id][i],
                        source.game_attributes.colors[&parent][j]
                    );
                    if role != "rim" {
                        assert_eq!(f.corner_uvs[i], source.faces[&parent].corner_uvs[j]);
                        assert_eq!(
                            out.game_attributes.uv1[id][i],
                            source.game_attributes.uv1[&parent][j]
                        );
                    }
                }
            }
        }
        let front = &out.faces[&p.output_roles["front"][0]];
        let diag = match front.quad_diagonal.unwrap() {
            QuadDiagonal::ZeroTwo => [front.vertices[0], front.vertices[2]],
            QuadDiagonal::OneThree => [front.vertices[1], front.vertices[3]],
        };
        assert!(
            diag.contains(&source.faces[&parent].vertices[1])
                && diag.contains(&source.faces[&parent].vertices[3])
        );
        for old in source.edges.values() {
            for pair in [
                old.vertices,
                old.vertices.map(|v| {
                    p.vertex_roles["back"][p.vertex_roles["front"]
                        .iter()
                        .position(|x| *x == v)
                        .unwrap()]
                }),
            ] {
                let edge = out
                    .edges
                    .values()
                    .find(|e| e.vertices.iter().all(|v| pair.contains(v)))
                    .unwrap();
                assert_eq!(edge.crease, old.crease);
                assert!(edge.seam);
            }
        }
    }
}
#[test]
fn warped_and_faceted_quad_sheets_retain_explicit_surface_diagonals() {
    let mut source = fixture(
        &[
            [-1., -1., 0.],
            [0., -1., 0.],
            [1., -1., 0.2],
            [-1., 1., 0.],
            [0., 1., 0.1],
            [1., 1., 0.3],
        ],
        &[vec![0, 1, 4, 3], vec![1, 2, 5, 4]],
    );
    for f in source.faces.values_mut() {
        f.quad_diagonal = Some(QuadDiagonal::ZeroTwo);
    }
    let (p, out) = shell(
        &source,
        QuadShellParams {
            thickness: 0.03,
            ..params(ShellPlacement::Inward)
        },
    );
    assert_eq!(p.output_roles["front"].len(), 2);
    assert_eq!(p.output_roles["back"].len(), 2);
    assert_eq!(p.output_roles["rim"].len(), 6);
    assert!(out.faces.values().all(|f| f.vertices.len() == 4));
    for (&a, &b) in p.vertex_roles["front"].iter().zip(&p.vertex_roles["back"]) {
        let d = (0..3)
            .map(|k| f64::from(out.vertices[&a][k] - out.vertices[&b][k]).powi(2))
            .sum::<f64>()
            .sqrt();
        assert!((d - 0.03).abs() < 1e-6);
    }
}
fn reject(source: &PolyMesh, faces: Vec<FaceId>, params: QuadShellParams) {
    let before = source.clone();
    assert!(plan(source, &Operation::QuadShell { faces, params }).is_err());
    assert_eq!(*source, before);
}
#[test]
fn rejects_nonquad_disconnected_partial_closed_and_invalid_weights_atomically() {
    let source = plane();
    let faces = source.faces.keys().copied().collect::<Vec<_>>();
    let vertex = *source.vertices.keys().next().unwrap();
    for weight in [0., -1., f32::NAN, f32::INFINITY] {
        reject(
            &source,
            faces.clone(),
            QuadShellParams {
                weights: vec![VertexThicknessWeight { vertex, weight }],
                ..params(ShellPlacement::Inward)
            },
        );
    }
    for thickness in [0., -1., 1e-20, f32::NAN] {
        reject(
            &source,
            faces.clone(),
            QuadShellParams {
                thickness,
                ..params(ShellPlacement::Centered)
            },
        );
    }
    reject(
        &source,
        faces.clone(),
        QuadShellParams {
            weights: vec![VertexThicknessWeight { vertex, weight: 1. }; 2],
            ..params(ShellPlacement::Inward)
        },
    );
    let triangle = fixture(
        &[[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]],
        &[vec![0, 1, 2]],
    );
    reject(
        &triangle,
        triangle.faces.keys().copied().collect(),
        params(ShellPlacement::Inward),
    );
    let disjoint = fixture(
        &[
            [0., 0., 0.],
            [1., 0., 0.],
            [1., 1., 0.],
            [0., 1., 0.],
            [3., 0., 0.],
            [4., 0., 0.],
            [4., 1., 0.],
            [3., 1., 0.],
        ],
        &[vec![0, 1, 2, 3], vec![4, 5, 6, 7]],
    );
    reject(
        &disjoint,
        disjoint.faces.keys().copied().collect(),
        params(ShellPlacement::Inward),
    );
    let joined = fixture(
        &[
            [0., 0., 0.],
            [1., 0., 0.],
            [1., 1., 0.],
            [0., 1., 0.],
            [2., 0., 0.],
            [2., 1., 0.],
        ],
        &[vec![0, 1, 2, 3], vec![1, 4, 5, 2]],
    );
    reject(
        &joined,
        vec![*joined.faces.keys().next().unwrap()],
        params(ShellPlacement::Inward),
    );
    let closed = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box { size: [2.; 3] }),
        )
        .unwrap(),
    )
    .unwrap();
    reject(
        &closed,
        closed.faces.keys().copied().collect(),
        params(ShellPlacement::Inward),
    );
}
