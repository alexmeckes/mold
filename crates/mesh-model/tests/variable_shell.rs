use mesh_model::variable_shell::*;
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
fn params(placement: ShellPlacement) -> VariableShellParams {
    VariableShellParams {
        thickness: 0.25,
        placement,
        weights: vec![],
    }
}
fn shell(source: &PolyMesh, params: VariableShellParams) -> (OperationPlan, PolyMesh) {
    let before = source.clone();
    let p = plan(
        source,
        &Operation::VariableShell {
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
fn all_placements_have_independent_positions_thickness_and_volume() {
    let m = plane();
    for (placement, front_z, back_z) in [
        (ShellPlacement::Inward, 0., -0.25),
        (ShellPlacement::Outward, 0.25, 0.),
        (ShellPlacement::Centered, 0.125, -0.125),
    ] {
        let (p, out) = shell(&m, params(placement));
        assert!((volume(&out) - 2.).abs() < 1e-6);
        assert_eq!(p.output_roles["front"].len(), 2);
        assert_eq!(p.output_roles["back"].len(), 2);
        assert_eq!(p.output_roles["rim"].len(), 8);
        assert_eq!(p.output_roles["source.0.faces"], p.output_roles["faces"]);
        for &v in &p.vertex_roles["front"] {
            assert_eq!(out.vertices[&v][2], front_z);
        }
        for &v in &p.vertex_roles["back"] {
            assert_eq!(out.vertices[&v][2], back_z);
        }
    }
}
#[test]
fn linear_weight_field_has_analytic_volume_and_all_sample_distances() {
    let m = plane();
    for placement in [
        ShellPlacement::Inward,
        ShellPlacement::Outward,
        ShellPlacement::Centered,
    ] {
        let weights = m
            .vertices
            .iter()
            .map(|(&vertex, p)| VertexThicknessWeight {
                vertex,
                weight: if p[0] < 0. { 1. } else { 3. },
            })
            .collect();
        let (p, out) = shell(
            &m,
            VariableShellParams {
                weights,
                ..params(placement)
            },
        );
        assert!((volume(&out) - 4.).abs() < 1e-6);
        for (&front, &back) in p.vertex_roles["front"].iter().zip(&p.vertex_roles["back"]) {
            let expected = if m.vertices[&front][0] < 0. {
                0.25
            } else {
                0.75
            };
            assert_eq!(out.vertices[&front][0], out.vertices[&back][0]);
            assert_eq!(out.vertices[&front][1], out.vertices[&back][1]);
            assert!((out.vertices[&front][2] - out.vertices[&back][2] - expected).abs() < 1e-6);
        }
    }
}
#[test]
fn holed_polygon_preserves_aperture_and_linear_field_volume() {
    let mut m = fixture(
        &[
            [-2., -2., 0.],
            [2., -2., 0.],
            [2., 2., 0.],
            [-2., 2., 0.],
            [-1., -1., 0.],
            [-1., 1., 0.],
            [1., 1., 0.],
            [1., -1., 0.],
        ],
        &[vec![0, 1, 2, 3, 4, 5, 6, 7]],
    );
    let f = *m.faces.keys().next().unwrap();
    m.faces.get_mut(&f).unwrap().hole_starts = vec![4];
    m.faces.get_mut(&f).unwrap().hole_names = vec!["port".into()];
    edges(&mut m);
    validate(&m).unwrap();
    let weights = m
        .vertices
        .iter()
        .map(|(&vertex, p)| VertexThicknessWeight {
            vertex,
            weight: 2. + p[0] * 0.5,
        })
        .collect();
    let (p, out) = shell(
        &m,
        VariableShellParams {
            weights,
            ..params(ShellPlacement::Centered)
        },
    );
    assert_eq!(p.output_roles["front"].len(), 8);
    assert_eq!(p.output_roles["rim"].len(), 16);
    assert_eq!(p.output_roles["hole.port.rim"].len(), 8);
    assert_eq!(p.edge_roles["hole.port.front"].len(), 4);
    assert_eq!(p.edge_roles["hole.port.back"].len(), 4);
    assert!((volume(&out) - 6.).abs() < 2e-6);
    assert!(out.faces.values().all(|f| f.vertices.len() == 3));
    // A ray through the logical hole misses both skins and all aperture walls.
    let spatial = spatial::SpatialIndex::new(&out).unwrap();
    assert!(
        spatial
            .ray_cast([0., 0., 2.], [0., 0., -1.])
            .unwrap()
            .is_none()
    );
}
#[test]
fn faceted_and_explicit_curved_sheets_support_varying_thickness() {
    for mut m in [
        fixture(
            &[
                [-1., -1., 0.],
                [0., -1., 0.],
                [1., -1., 0.25],
                [-1., 1., 0.],
                [0., 1., 0.],
                [1., 1., 0.25],
            ],
            &[vec![0, 1, 4, 3], vec![1, 2, 5, 4]],
        ),
        fixture(
            &[[-1., -1., 0.], [1., -1., 0.], [1., 1., 0.25], [-1., 1., 0.]],
            &[vec![0, 1, 2, 3]],
        ),
    ] {
        if m.faces.len() == 1 {
            m.faces.values_mut().next().unwrap().quad_diagonal = Some(QuadDiagonal::ZeroTwo);
        }
        let weights = m
            .vertices
            .keys()
            .enumerate()
            .map(|(i, &vertex)| VertexThicknessWeight {
                vertex,
                weight: 1. + i as f32 * 0.1,
            })
            .collect();
        let (p, out) = shell(
            &m,
            VariableShellParams {
                thickness: 0.05,
                weights,
                ..params(ShellPlacement::Inward)
            },
        );
        assert!(volume(&out) > 0.);
        for (&front, &back) in p.vertex_roles["front"].iter().zip(&p.vertex_roles["back"]) {
            let distance = (0..3)
                .map(|k| f64::from(out.vertices[&front][k] - out.vertices[&back][k]).powi(2))
                .sum::<f64>()
                .sqrt();
            let index = m.vertices.keys().position(|&v| v == front).unwrap();
            assert!(
                (distance - f64::from(0.05f32) * f64::from(1. + index as f32 * 0.1)).abs() < 1e-6
            );
        }
    }
}
#[test]
fn source_corner_fields_material_shading_edge_policies_and_ancestry_survive() {
    let mut m = plane();
    let parent = *m.faces.keys().next().unwrap();
    m.game_attributes
        .uv1
        .insert(parent, vec![[0., 3.], [1., 4.], [2., 5.], [3., 6.]]);
    m.game_attributes.colors.insert(
        parent,
        vec![
            [0., 0., 0., 1.],
            [1., 0., 0., 1.],
            [1., 1., 0., 1.],
            [0., 1., 0., 1.],
        ],
    );
    let (p, out) = shell(&m, params(ShellPlacement::Inward));
    let source = &m.faces[&parent];
    let mut back_source = BTreeMap::new();
    for (&a, &b) in p.vertex_roles["front"].iter().zip(&p.vertex_roles["back"]) {
        back_source.insert(b, a);
    }
    for role in ["front", "back"] {
        for id in &p.output_roles[role] {
            let face = &out.faces[id];
            assert_eq!(face.material, 7);
            assert_eq!(face.shading, FaceShading::Smooth);
            assert_eq!(p.provenance[id], vec![parent]);
            for (i, &v) in face.vertices.iter().enumerate() {
                let v = if role == "back" { back_source[&v] } else { v };
                let j = source.vertices.iter().position(|&x| x == v).unwrap();
                assert_eq!(face.corner_uvs[i], source.corner_uvs[j]);
                assert_eq!(
                    out.game_attributes.uv1[id][i],
                    m.game_attributes.uv1[&parent][j]
                );
                assert_eq!(
                    out.game_attributes.colors[id][i],
                    m.game_attributes.colors[&parent][j]
                );
            }
        }
    }
    for id in &p.output_roles["rim"] {
        assert_eq!(out.faces[id].shading, FaceShading::Flat);
        assert_eq!(out.faces[id].material, 7);
        assert_eq!(out.game_attributes.uv1[id], out.faces[id].corner_uvs);
        assert_eq!(p.provenance[id], vec![parent]);
        let f = &out.faces[id];
        for (i, &v) in f.vertices.iter().enumerate() {
            let source_v = back_source.get(&v).copied().unwrap_or(v);
            let j = source.vertices.iter().position(|&x| x == source_v).unwrap();
            assert_eq!(
                out.game_attributes.colors[id][i],
                m.game_attributes.colors[&parent][j]
            );
        }
    }
    for e in m.edges.values() {
        for pair in [
            e.vertices,
            e.vertices.map(|v| {
                p.vertex_roles["back"][p.vertex_roles["front"]
                    .iter()
                    .position(|&x| x == v)
                    .unwrap()]
            }),
        ] {
            let e = out
                .edges
                .values()
                .find(|e| e.vertices.iter().all(|v| pair.contains(v)))
                .unwrap();
            assert!(e.seam);
            assert_eq!(e.crease, 0.625);
        }
    }
}
fn reject(m: &PolyMesh, faces: Vec<FaceId>, params: VariableShellParams) {
    let before = m.clone();
    assert!(plan(m, &Operation::VariableShell { faces, params }).is_err());
    assert_eq!(*m, before);
}
#[test]
fn invalid_weights_thickness_selection_and_closed_components_reject_atomically() {
    let m = plane();
    let faces = m.faces.keys().copied().collect::<Vec<_>>();
    let vertex = *m.vertices.keys().next().unwrap();
    for weight in [0., -1., f32::NAN, f32::INFINITY] {
        reject(
            &m,
            faces.clone(),
            VariableShellParams {
                weights: vec![VertexThicknessWeight { vertex, weight }],
                ..params(ShellPlacement::Inward)
            },
        );
    }
    for thickness in [0., -1., f32::NAN, f32::INFINITY, 1e-20] {
        reject(
            &m,
            faces.clone(),
            VariableShellParams {
                thickness,
                ..params(ShellPlacement::Centered)
            },
        );
    }
    reject(
        &m,
        faces.clone(),
        VariableShellParams {
            weights: vec![VertexThicknessWeight { vertex, weight: 1. }; 2],
            ..params(ShellPlacement::Inward)
        },
    );
    reject(
        &m,
        faces.clone(),
        VariableShellParams {
            weights: vec![VertexThicknessWeight {
                vertex: VertexId(9999),
                weight: 1.,
            }],
            ..params(ShellPlacement::Inward)
        },
    );
    reject(&m, vec![], params(ShellPlacement::Inward));
    reject(&m, vec![faces[0], faces[0]], params(ShellPlacement::Inward));
    let closed = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box { size: [2., 2., 2.] }),
        )
        .unwrap(),
    )
    .unwrap();
    reject(
        &closed,
        closed.faces.keys().copied().collect(),
        params(ShellPlacement::Inward),
    );
    reject(
        &closed,
        vec![*closed.faces.keys().next().unwrap()],
        params(ShellPlacement::Inward),
    );
}
#[test]
fn distant_coordinates_nonmanifold_winding_contacts_and_unrelated_preservation() {
    let mut translated = plane();
    for p in translated.vertices.values_mut() {
        p[0] += 3e7;
    }
    reject(
        &translated,
        translated.faces.keys().copied().collect(),
        params(ShellPlacement::Inward),
    );
    let nonmanifold = fixture(
        &[
            [0., 0., 0.],
            [1., 0., 0.],
            [0., 1., 0.],
            [0., 0., 1.],
            [0., -1., 0.],
        ],
        &[vec![0, 1, 2], vec![1, 0, 3], vec![0, 1, 4]],
    );
    reject(
        &nonmanifold,
        nonmanifold.faces.keys().copied().collect(),
        params(ShellPlacement::Inward),
    );
    let winding = fixture(
        &[[0., 0., 0.], [1., 0., 0.], [0., 1., 0.], [0., -1., 0.]],
        &[vec![0, 1, 2], vec![0, 1, 3]],
    );
    reject(
        &winding,
        winding.faces.keys().copied().collect(),
        params(ShellPlacement::Inward),
    );
    let mut m = fixture(
        &[
            [-2., -1., 0.],
            [2., -1., 0.],
            [2., 1., 0.],
            [-2., 1., 0.],
            [-2., -1., -0.25],
            [2., -1., -0.25],
            [2., 1., -0.25],
            [-2., 1., -0.25],
        ],
        &[vec![0, 1, 2, 3], vec![4, 5, 6, 7]],
    );
    let faces = m.faces.keys().copied().collect::<Vec<_>>();
    reject(&m, vec![faces[0]], params(ShellPlacement::Inward));
    for v in m.faces[&faces[1]].vertices.clone() {
        m.vertices.get_mut(&v).unwrap()[0] += 10.;
    }
    let p = plan(
        &m,
        &Operation::VariableShell {
            faces: vec![faces[0]],
            params: params(ShellPlacement::Inward),
        },
    )
    .unwrap();
    let out = evaluate_reference(&p).unwrap();
    assert_eq!(out.faces[&faces[1]], m.faces[&faces[1]]);
    for &v in &m.faces[&faces[1]].vertices {
        assert_eq!(out.vertices[&v], m.vertices[&v]);
    }
    for (&id, e) in &m.edges {
        if e.vertices
            .iter()
            .all(|v| m.faces[&faces[1]].vertices.contains(v))
        {
            assert_eq!(&out.edges[&id], e);
        }
    }
}

#[test]
fn original_operands_source_bounds_exhaustion_and_normal_cancellation_are_atomic() {
    let m = plane();
    // The product is moderate, but a huge original base operand cannot hide
    // behind multiplication by a tiny weight in final-feature conditioning.
    let weights = m
        .vertices
        .keys()
        .map(|&vertex| VertexThicknessWeight {
            vertex,
            weight: 1e-20,
        })
        .collect();
    reject(
        &m,
        m.faces.keys().copied().collect(),
        VariableShellParams {
            thickness: 1e20,
            weights,
            ..params(ShellPlacement::Inward)
        },
    );
    let mut exhausted = m.clone();
    exhausted.next_id = u64::MAX;
    reject(
        &exhausted,
        exhausted.faces.keys().copied().collect(),
        params(ShellPlacement::Inward),
    );
    let mut too_large = m.clone();
    while too_large.vertices.len() <= 16384 {
        let v = VertexId(too_large.next_id);
        too_large.next_id += 1;
        too_large.vertices.insert(v, [100., 100., 100.]);
    }
    let error = plan(
        &too_large,
        &Operation::VariableShell {
            faces: too_large.faces.keys().copied().collect(),
            params: params(ShellPlacement::Inward),
        },
    )
    .unwrap_err()
    .to_string();
    assert!(error.contains("source exceeds"));
    let fold = fixture(
        &[[0., 0., 0.], [0., 1., 0.], [-1., 0., 0.], [-1., 0., 1e-10]],
        &[vec![0, 1, 2], vec![1, 0, 3]],
    );
    reject(
        &fold,
        fold.faces.keys().copied().collect(),
        params(ShellPlacement::Inward),
    );
}
