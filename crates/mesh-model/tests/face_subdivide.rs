use mesh_model::*;
use std::collections::BTreeMap;

fn primitive(p: Primitive) -> PolyMesh {
    evaluate_reference(&plan(&PolyMesh::default(), &Operation::Primitive(p)).unwrap()).unwrap()
}
fn subdivide(m: &PolyMesh, faces: Vec<FaceId>, segments: u32) -> (OperationPlan, PolyMesh) {
    let p = plan(m, &Operation::SubdivideFaces { faces, segments }).unwrap();
    let out = evaluate_reference(&p).unwrap();
    (p, out)
}
fn measures(m: &PolyMesh) -> (f64, f64) {
    let t = triangulate(m).unwrap();
    let mut area = 0.;
    let mut volume = 0.;
    for tri in t.mesh.triangles {
        let [a, b, c] = tri.map(|i| t.mesh.positions[i as usize].map(f64::from));
        let cross = |a: [f64; 3], b: [f64; 3]| {
            [
                a[1] * b[2] - a[2] * b[1],
                a[2] * b[0] - a[0] * b[2],
                a[0] * b[1] - a[1] * b[0],
            ]
        };
        let normal = cross(
            std::array::from_fn(|k| b[k] - a[k]),
            std::array::from_fn(|k| c[k] - a[k]),
        );
        area += normal.iter().map(|v| v * v).sum::<f64>().sqrt() / 2.;
        volume += a
            .into_iter()
            .zip(cross(b, c))
            .map(|(a, b)| a * b)
            .sum::<f64>()
            / 6.;
    }
    (area, volume)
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
        for (i, ring) in boundaries.iter().enumerate() {
            if i != 0 {
                starts.push(vertices.len() as u32);
            }
            vertices.extend(ring.iter().map(|i| VertexId(*i as u64 + 1)));
        }
        m.faces.insert(
            id,
            PolyFace {
                corner_uvs: vec![[0.; 2]; vertices.len()],
                vertices,
                material: 0,
                quad_diagonal: None,
                shading: Default::default(),
                hole_starts: starts,
                hole_names: (1..boundaries.len()).map(|i| format!("hole{i}")).collect(),
            },
        );
    }
    let mut edges = BTreeMap::new();
    for f in m.faces.values() {
        for (a, b) in f.boundary_corner_pairs().unwrap() {
            let mut pair = [f.vertices[a], f.vertices[b]];
            pair.sort();
            edges.insert(pair, ());
        }
    }
    for (vertices, ()) in edges {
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
#[test]
fn selective_cube_grid_preserves_geometry_fields_policies_and_unaffected_ids() {
    let mut m = primitive(Primitive::Box { size: [2.; 3] });
    let top = *m
        .faces
        .iter()
        .find(|(_, f)| f.vertices.iter().all(|v| m.vertices[v][2] == 1.))
        .unwrap()
        .0;
    m.faces.get_mut(&top).unwrap().shading = FaceShading::Smooth;
    for (&id, f) in &mut m.faces {
        f.material = id.0 as u32;
        f.corner_uvs = vec![[0., 0.], [0., 0.], [1., 1.], [0., 0.]];
        m.game_attributes.uv1.insert(
            id,
            f.corner_uvs
                .iter()
                .map(|uv| [uv[0] + 10., uv[1] - 2.])
                .collect(),
        );
        m.game_attributes.colors.insert(
            id,
            vec![
                [0., 0., 0., 1.],
                [0., 0., 0., 1.],
                [1., 1., 1., 1.],
                [0., 0., 0., 1.],
            ],
        );
    }
    for e in m.edges.values_mut() {
        e.seam = true;
        e.crease = 0.625;
    }
    let before = m.clone();
    let (p, out) = subdivide(&m, vec![top], 4);
    assert_eq!(m, before);
    let (area, volume) = measures(&out);
    assert!((area - 24.).abs() < 1e-10);
    assert!((volume - 8.).abs() < 1e-10);
    assert_eq!(out.faces.len(), 21);
    assert_eq!(out.vertices.len(), 29);
    assert_eq!(p.output_roles["faces"].len(), 16);
    assert_eq!(p.output_roles["conformed"].len(), 4);
    assert_eq!(p.edge_roles["descendants"].len(), 16);
    assert_eq!(p.edge_roles["interior"].len(), 24);
    for (&v, &point) in &m.vertices {
        assert_eq!(out.vertices[&v], point);
    }
    for (&id, face) in &m.faces {
        if id != top && !p.output_roles["conformed"].contains(&id) {
            assert_eq!(out.faces[&id], *face);
            assert_eq!(out.game_attributes.uv1[&id], m.game_attributes.uv1[&id]);
        }
    }
    for id in &p.edge_roles["descendants"] {
        assert!(out.edges[id].seam);
        assert_eq!(out.edges[id].crease, 0.625);
    }
    for id in &p.edge_roles["interior"] {
        assert!(!out.edges[id].seam);
        assert_eq!(out.edges[id].crease, 0.);
    }
    let parent = &m.faces[&top];
    // The quad field is explicitly bilinear: its center is 1/4, although
    // the source polygon's chosen triangulation can produce a different field.
    let center = *out
        .vertices
        .iter()
        .find(|(_, p)| **p == [0., 0., 1.])
        .unwrap()
        .0;
    let mut centers = 0;
    for &id in &p.output_roles["faces"] {
        let face = &out.faces[&id];
        assert_eq!(p.provenance[&id], vec![top]);
        assert_eq!(face.material, parent.material);
        assert_eq!(face.shading, parent.shading);
        for (i, &v) in face.vertices.iter().enumerate() {
            if v == center {
                centers += 1;
                assert_eq!(face.corner_uvs[i], [0.25; 2]);
                assert_eq!(out.game_attributes.uv1[&id][i], [10.25, -1.75]);
                assert_eq!(out.game_attributes.colors[&id][i], [0.25, 0.25, 0.25, 1.]);
            }
        }
    }
    assert_eq!(centers, 4);
}
#[test]
fn mixed_triangle_quad_grids_share_all_edge_samples_and_winding() {
    let mut m = fixture(
        &[
            [0., 0., 0.],
            [2., 0., 0.],
            [2., 2., 0.],
            [0., 2., 0.],
            [4., 0., 0.],
        ],
        &[vec![vec![0, 1, 2, 3]], vec![vec![1, 4, 2]]],
    );
    for (&id, f) in &mut m.faces {
        f.corner_uvs = f
            .vertices
            .iter()
            .map(|v| [m.vertices[v][0] + id.0 as f32, m.vertices[v][1]])
            .collect();
    }
    let (p, out) = subdivide(&m, m.faces.keys().copied().collect(), 3);
    assert_eq!(p.output_roles["faces"].len(), 18);
    assert_eq!(
        out.faces.values().filter(|f| f.vertices.len() == 3).count(),
        9
    );
    assert_eq!(
        out.faces.values().filter(|f| f.vertices.len() == 4).count(),
        9
    );
    assert!((measures(&out).0 - 6.).abs() < 1e-6);
    for &v in &p.vertex_roles["inserted"] {
        let point = out.vertices[&v];
        if point[0] == 2. && point[1] > 0. && point[1] < 2. {
            let incident = out
                .faces
                .values()
                .filter(|f| f.vertices.contains(&v))
                .count();
            assert!(incident >= 3);
        }
    }
    for face in out.faces.values() {
        for triangle in face_triangles(&out, face).unwrap() {
            let [a, b, c] = triangle.map(|i| out.vertices[&face.vertices[i]]);
            assert!((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]) > 0.);
        }
    }
}
#[test]
fn triangle_grid_preserves_affine_attributes_at_barycentric_samples() {
    let mut m = fixture(
        &[[0., 0., 0.], [3., 0., 0.], [0., 3., 0.]],
        &[vec![vec![0, 1, 2]]],
    );
    let id = *m.faces.keys().next().unwrap();
    m.faces.get_mut(&id).unwrap().corner_uvs = vec![[0., 0.], [1., 0.], [0., 1.]];
    let (_, out) = subdivide(&m, vec![id], 3);
    assert_eq!(out.faces.len(), 9);
    assert!((measures(&out).0 - 4.5).abs() < 1e-6);
    assert!(out.vertices.values().any(|p| *p == [1., 1., 0.]));
    for face in out.faces.values() {
        for (v, uv) in face.vertices.iter().zip(&face.corner_uvs) {
            assert!((uv[0] - out.vertices[v][0] / 3.).abs() < 1e-7);
            assert!((uv[1] - out.vertices[v][1] / 3.).abs() < 1e-7);
        }
    }
}
#[test]
fn conformed_hole_neighbor_keeps_rings_names_and_its_own_chart() {
    let mut m = fixture(
        &[
            [-4., -4., 0.],
            [4., -4., 0.],
            [4., 4., 0.],
            [-4., 4., 0.],
            [-1., -1., 0.],
            [-1., 1., 0.],
            [1., 1., 0.],
            [1., -1., 0.],
            [-1., -1., 1.],
            [-1., 1., 1.],
        ],
        &[
            vec![vec![0, 1, 2, 3], vec![4, 5, 6, 7]],
            vec![vec![5, 4, 8, 9]],
        ],
    );
    let ids = m.faces.keys().copied().collect::<Vec<_>>();
    m.faces.get_mut(&ids[0]).unwrap().corner_uvs = (0..8).map(|i| [i as f32, 10.]).collect();
    m.game_attributes
        .uv1
        .insert(ids[0], (0..8).map(|i| [2. * i as f32, 20.]).collect());
    let (p, out) = subdivide(&m, vec![ids[1]], 4);
    let face = &out.faces[&ids[0]];
    assert_eq!(p.output_roles["conformed"], vec![ids[0]]);
    assert_eq!(face.hole_starts, vec![4]);
    assert_eq!(face.hole_names, vec!["hole1"]);
    assert_eq!(face.rings().unwrap()[1].len(), 7);
    assert_eq!(measures(&out).0, 62.);
    for (i, &v) in face.vertices.iter().enumerate() {
        let point = out.vertices[&v];
        if point[0] == -1. && point[1] > -1. && point[1] < 1. {
            let expected = 4. + (point[1] + 1.) / 2.;
            assert_eq!(face.corner_uvs[i], [expected, 10.]);
            assert_eq!(out.game_attributes.uv1[&ids[0]][i], [2. * expected, 20.]);
        }
    }
}
#[test]
fn invalid_selection_geometry_precision_and_budgets_leave_source_unchanged() {
    let m = primitive(Primitive::Plane { size: [2.; 2] });
    let id = *m.faces.keys().next().unwrap();
    let before = m.clone();
    for (faces, segments) in [
        (vec![], 2),
        (vec![id, id], 2),
        (vec![FaceId(u64::MAX)], 2),
        (vec![id], 0),
        (vec![id], 1),
        (vec![id], 33),
        (vec![id], u32::MAX),
    ] {
        assert!(plan(&m, &Operation::SubdivideFaces { faces, segments }).is_err());
        assert_eq!(m, before);
    }
    let mut warped = m.clone();
    let v = warped.faces[&id].vertices[3];
    warped.vertices.get_mut(&v).unwrap()[2] = 0.01;
    assert!(
        plan(
            &warped,
            &Operation::SubdivideFaces {
                faces: vec![id],
                segments: 2
            }
        )
        .is_err()
    );
    let concave = fixture(
        &[[0., 0., 0.], [2., 0., 0.], [0.5, 0.5, 0.], [0., 2., 0.]],
        &[vec![vec![0, 1, 2, 3]]],
    );
    assert!(
        plan(
            &concave,
            &Operation::SubdivideFaces {
                faces: concave.faces.keys().copied().collect(),
                segments: 2
            }
        )
        .is_err()
    );
    let mut translated = m.clone();
    for point in translated.vertices.values_mut() {
        point[0] += 1_000_000.;
    }
    assert!(
        plan(
            &translated,
            &Operation::SubdivideFaces {
                faces: vec![id],
                segments: 3
            }
        )
        .is_err()
    );
    let cube = primitive(Primitive::Box { size: [2.; 3] });
    assert!(
        plan(
            &cube,
            &Operation::SubdivideFaces {
                faces: cube.faces.keys().copied().collect(),
                segments: 32
            }
        )
        .is_ok()
    );
    // Four split boundaries would create a 128-corner unselected quad.
    let one = *cube.faces.keys().next().unwrap();
    assert!(
        plan(
            &cube,
            &Operation::SubdivideFaces {
                faces: cube.faces.keys().copied().filter(|f| *f != one).collect(),
                segments: 32
            }
        )
        .is_err()
    );
}

#[test]
fn skewed_quad_in_an_oblique_plane_preserves_area_and_bilinear_grid() {
    let m = fixture(
        &[[0., 0., 0.], [4., 0., 4.], [3., 2., 5.], [0., 2., 2.]],
        &[vec![vec![0, 1, 2, 3]]],
    );
    let parent = *m.faces.keys().next().unwrap();
    let (p, out) = subdivide(&m, vec![parent], 4);
    assert!((measures(&out).0 - 7. * 3f64.sqrt()).abs() < 1e-10);
    assert_eq!(out.faces.len(), 16);
    assert!(out.vertices.values().any(|p| *p == [1.75, 1., 2.75]));
    for point in out.vertices.values() {
        assert_eq!(point[2], point[0] + point[1]);
    }
    for id in &p.output_roles["faces"] {
        assert!(!out.game_attributes.uv1.contains_key(id));
        assert!(!out.game_attributes.colors.contains_key(id));
    }
    let mut declared = m.clone();
    declared.faces.get_mut(&parent).unwrap().quad_diagonal = Some(QuadDiagonal::ZeroTwo);
    assert!(
        plan(
            &declared,
            &Operation::SubdivideFaces {
                faces: vec![parent],
                segments: 4
            }
        )
        .is_err()
    );
    let mut oversized = m.clone();
    oversized
        .vertices
        .extend((10000..26385).map(|i| (VertexId(i), [0.; 3])));
    let error = plan(
        &oversized,
        &Operation::SubdivideFaces {
            faces: vec![parent],
            segments: 2,
        },
    )
    .unwrap_err()
    .to_string();
    // The source resource guard runs before invalid ID/unused-vertex validation.
    assert!(error.contains("source exceeds"));
}
