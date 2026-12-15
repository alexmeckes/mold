use mesh_model::*;
use std::collections::{BTreeMap, BTreeSet};

fn fixture(diagonal: QuadDiagonal) -> PolyMesh {
    let mut mesh = PolyMesh::default();
    for (i, position) in [
        [0., 0., 0.],
        [2., 0., 0.],
        [2., 2., 0.5],
        [0., 2., 0.],
        [4., 0., 0.],
        [4., 2., -0.25],
        [8., 0., 0.],
        [10., 0., 0.],
        [10., 2., 0.5],
        [8., 2., 0.],
    ]
    .into_iter()
    .enumerate()
    {
        mesh.vertices.insert(VertexId(i as u64 + 1), position);
    }
    mesh.next_id = 11;
    for (i, vertices) in [[1, 2, 3, 4], [2, 5, 6, 3], [7, 8, 9, 10]]
        .into_iter()
        .enumerate()
    {
        let id = FaceId(mesh.next_id);
        mesh.next_id += 1;
        let shift = i as f32 * 10.;
        mesh.faces.insert(
            id,
            PolyFace {
                vertices: vertices.into_iter().map(VertexId).collect(),
                corner_uvs: vec![
                    [shift, 1.],
                    [shift + 2., 0.],
                    [shift + 7., 5.],
                    [shift - 1., 3.],
                ],
                material: 3 + i as u32,
                quad_diagonal: Some(diagonal),
                shading: FaceShading::Smooth,
                hole_starts: vec![],
                hole_names: vec![],
            },
        );
        mesh.game_attributes.uv1.insert(
            id,
            vec![[shift, 0.], [shift, 1.], [shift + 1., 0.], [shift, 0.]],
        );
        mesh.game_attributes.colors.insert(
            id,
            vec![
                [0., 0., 0., 1.],
                [1., 0., 0., 0.5],
                [0., 1., 0., 1.],
                [0., 0., 1., 0.25],
            ],
        );
    }
    let mut pairs = BTreeSet::new();
    for face in mesh.faces.values() {
        for (a, b) in face.boundary_corner_pairs().unwrap() {
            let mut pair = [face.vertices[a], face.vertices[b]];
            pair.sort();
            pairs.insert(pair);
        }
    }
    for vertices in pairs {
        mesh.edges.insert(
            EdgeId(mesh.next_id),
            PolyEdge {
                vertices,
                seam: true,
                crease: 0.75,
            },
        );
        mesh.next_id += 1;
    }
    validate(&mesh).unwrap();
    mesh
}
fn subdivide(mesh: &PolyMesh, faces: Vec<FaceId>, segments: u32) -> (OperationPlan, PolyMesh) {
    let plan = plan(mesh, &Operation::SubdivideSurfaceFaces { faces, segments }).unwrap();
    let out = evaluate_reference(&plan).unwrap();
    validate(&out).unwrap();
    (plan, out)
}
fn physical_triangles(diagonal: QuadDiagonal) -> [[usize; 3]; 2] {
    match diagonal {
        QuadDiagonal::ZeroTwo => [[0, 1, 2], [0, 2, 3]],
        QuadDiagonal::OneThree => [[0, 1, 3], [1, 2, 3]],
    }
}
// An independent XY barycentric oracle: all fixtures are graphs over rectangles.
fn barycentric(
    source: &PolyMesh,
    face: &PolyFace,
    triangle: [usize; 3],
    p: [f32; 3],
) -> Option<[f64; 3]> {
    let [a, b, c] = triangle.map(|i| source.vertices[&face.vertices[i]].map(f64::from));
    let det = (b[1] - c[1]) * (a[0] - c[0]) + (c[0] - b[0]) * (a[1] - c[1]);
    let u =
        ((b[1] - c[1]) * (f64::from(p[0]) - c[0]) + (c[0] - b[0]) * (f64::from(p[1]) - c[1])) / det;
    let v =
        ((c[1] - a[1]) * (f64::from(p[0]) - c[0]) + (a[0] - c[0]) * (f64::from(p[1]) - c[1])) / det;
    let w = [u, v, 1. - u - v];
    let z = w[0] * a[2] + w[1] * b[2] + w[2] * c[2];
    if w.iter().all(|x| *x >= -2e-6 && *x <= 1. + 2e-6) && (z - f64::from(p[2])).abs() < 2e-6 {
        Some(w)
    } else {
        None
    }
}
fn check_field<const N: usize>(
    values: &[[f32; N]],
    triangle: [usize; 3],
    weights: [f64; 3],
    actual: [f32; N],
) {
    for (axis, &actual) in actual.iter().enumerate() {
        let expected = (0..3)
            .map(|i| weights[i] * f64::from(values[triangle[i]][axis]))
            .sum::<f64>();
        assert!(
            (expected - f64::from(actual)).abs() < 4e-6,
            "{expected} != {actual}"
        );
    }
}
fn triangle_area(points: [[f32; 3]; 3]) -> f64 {
    let [a, b, c] = points.map(|p| p.map(f64::from));
    let ab: [f64; 3] = std::array::from_fn(|i| b[i] - a[i]);
    let ac: [f64; 3] = std::array::from_fn(|i| c[i] - a[i]);
    let normal = [
        ab[1] * ac[2] - ab[2] * ac[1],
        ab[2] * ac[0] - ab[0] * ac[2],
        ab[0] * ac[1] - ab[1] * ac[0],
    ];
    // All fixture surfaces have positive XY orientation; preserve it per child.
    assert!(normal[2] > 0.);
    normal.iter().map(|x| x * x).sum::<f64>().sqrt() / 2.
}
fn assert_surface_and_fields(source: &PolyMesh, plan: &OperationPlan, out: &PolyMesh) {
    let mut areas = BTreeMap::<FaceId, f64>::new();
    for &id in &plan.output_roles["physical_triangles"] {
        let face = &out.faces[&id];
        assert_eq!(face.vertices.len(), 3);
        assert_eq!(face.quad_diagonal, None);
        let parent_id = plan.provenance[&id][0];
        let parent = &source.faces[&parent_id];
        *areas.entry(parent_id).or_default() +=
            triangle_area(std::array::from_fn(|i| out.vertices[&face.vertices[i]]));
        assert_eq!(face.material, parent.material);
        assert_eq!(face.shading, parent.shading);
        let physical = physical_triangles(parent.quad_diagonal.unwrap());
        // Every child lies wholly on ONE source physical triangle, so none
        // bridges or smooths the original diagonal ridge.
        let triangle = *physical
            .iter()
            .find(|&&triangle| {
                face.vertices
                    .iter()
                    .all(|v| barycentric(source, parent, triangle, out.vertices[v]).is_some())
            })
            .expect("child crosses physical ridge");
        for (i, v) in face.vertices.iter().enumerate() {
            let weights = barycentric(source, parent, triangle, out.vertices[v]).unwrap();
            check_field(&parent.corner_uvs, triangle, weights, face.corner_uvs[i]);
            check_field(
                &source.game_attributes.uv1[&parent_id],
                triangle,
                weights,
                out.game_attributes.uv1[&id][i],
            );
            check_field(
                &source.game_attributes.colors[&parent_id],
                triangle,
                weights,
                out.game_attributes.colors[&id][i],
            );
        }
    }
    for (parent, area) in areas {
        let face = &source.faces[&parent];
        let expected = physical_triangles(face.quad_diagonal.unwrap())
            .into_iter()
            .map(|t| triangle_area(t.map(|i| source.vertices[&face.vertices[i]])))
            .sum::<f64>();
        assert!((area - expected).abs() < 4e-6);
    }
    for (&id, position) in &source.vertices {
        assert_eq!(out.vertices[&id], *position);
    }
}
fn assert_no_t_junctions(mesh: &PolyMesh) {
    for edge in mesh.edges.values() {
        let [a, b] = edge.vertices.map(|v| mesh.vertices[&v].map(f64::from));
        let delta: [f64; 3] = std::array::from_fn(|i| b[i] - a[i]);
        let length2 = delta.iter().map(|x| x * x).sum::<f64>();
        for (&id, p) in &mesh.vertices {
            if edge.vertices.contains(&id) {
                continue;
            }
            let p = p.map(f64::from);
            let t = (0..3).map(|i| (p[i] - a[i]) * delta[i]).sum::<f64>() / length2;
            if t <= 1e-6 || t >= 1. - 1e-6 {
                continue;
            }
            let distance2 = (0..3)
                .map(|i| (p[i] - a[i] - t * delta[i]).powi(2))
                .sum::<f64>();
            assert!(
                distance2 > length2 * 1e-12,
                "vertex {id:?} lies inside edge {:?}",
                edge.vertices
            );
        }
    }
}
#[test]
fn both_declared_diagonals_preserve_physical_surfaces_and_piecewise_fields() {
    for diagonal in [QuadDiagonal::ZeroTwo, QuadDiagonal::OneThree] {
        let source = fixture(diagonal);
        let faces = source.faces.keys().copied().take(2).collect();
        let (plan, out) = subdivide(&source, faces, 4);
        assert_eq!(plan.output_roles["faces"].len(), 64);
        assert_eq!(plan.output_roles["physical_triangles"].len(), 64);
        assert!(plan.output_roles["conformed"].is_empty());
        assert_surface_and_fields(&source, &plan, &out);
        assert_no_t_junctions(&out);
        // The midpoint remains on the authored ridge, with the two endpoint
        // fields averaged. A bilinear quad center would use all four corners.
        let first = source.faces.values().next().unwrap();
        let ends = match diagonal {
            QuadDiagonal::ZeroTwo => [0, 2],
            QuadDiagonal::OneThree => [1, 3],
        };
        let middle: [f32; 3] = std::array::from_fn(|axis| {
            (source.vertices[&first.vertices[ends[0]]][axis]
                + source.vertices[&first.vertices[ends[1]]][axis])
                / 2.
        });
        let middle_id = *out.vertices.iter().find(|(_, p)| **p == middle).unwrap().0;
        assert_eq!(
            out.faces
                .values()
                .filter(|f| f.vertices.contains(&middle_id))
                .count(),
            6
        );
    }
}
#[test]
fn selected_warped_quad_conforms_unselected_warped_neighbor_and_protected_edges() {
    for diagonal in [QuadDiagonal::ZeroTwo, QuadDiagonal::OneThree] {
        let source = fixture(diagonal);
        let ids = source.faces.keys().copied().collect::<Vec<_>>();
        let (plan, out) = subdivide(&source, vec![ids[0]], 4);
        assert_eq!(plan.output_roles["faces"].len(), 32);
        assert_eq!(plan.output_roles["conformed"].len(), 9);
        assert_eq!(plan.output_roles["physical_triangles"].len(), 41);
        assert_eq!(out.faces[&ids[2]], source.faces[&ids[2]]);
        assert!(!out.faces.contains_key(&ids[1]));
        assert_surface_and_fields(&source, &plan, &out);
        assert_no_t_junctions(&out);
        assert_eq!(plan.edge_roles["descendants"].len(), 16);
        for id in &plan.edge_roles["descendants"] {
            assert!(out.edges[id].seam);
            assert_eq!(out.edges[id].crease, 0.75);
        }
        for id in &plan.edge_roles["interior"] {
            assert!(!out.edges[id].seam);
            assert_eq!(out.edges[id].crease, 0.);
        }
        // All four shared-edge segments are topologically incident to exactly
        // two faces, even though each parent retains a separate corner chart.
        for edge in out
            .edges
            .values()
            .filter(|e| e.vertices.iter().all(|v| out.vertices[v][0] == 2.))
        {
            let incident = out
                .faces
                .values()
                .filter(|f| edge.vertices.iter().all(|v| f.vertices.contains(v)))
                .count();
            assert_eq!(incident, 2);
        }
    }
}
fn plan_old(source: &PolyMesh, face: FaceId) -> OperationPlan {
    plan(
        source,
        &Operation::SubdivideFaces {
            faces: vec![face],
            segments: 4,
        },
    )
    .unwrap()
}
#[test]
fn ordinary_planar_quad_keeps_bilinear_quads_and_original_metadata_shape() {
    let mut source = fixture(QuadDiagonal::ZeroTwo);
    let ids = source.faces.keys().copied().collect::<Vec<_>>();
    // Keep only the disconnected third quad to isolate ordinary behavior.
    source.faces.retain(|id, _| *id == ids[2]);
    source
        .vertices
        .retain(|v, _| source.faces[&ids[2]].vertices.contains(v));
    source
        .edges
        .retain(|_, e| e.vertices.iter().all(|v| source.vertices.contains_key(v)));
    source.game_attributes.uv1.retain(|id, _| *id == ids[2]);
    source.game_attributes.colors.retain(|id, _| *id == ids[2]);
    for p in source.vertices.values_mut() {
        p[2] = 0.;
    }
    source.faces.get_mut(&ids[2]).unwrap().quad_diagonal = None;
    let (plan, out) = subdivide(&source, vec![ids[2]], 4);
    let ordinary = plan_old(&source, ids[2]);
    assert_eq!(out, evaluate_reference(&ordinary).unwrap());
    assert_eq!(plan.output_roles, ordinary.output_roles);
    assert_eq!(plan.edge_roles, ordinary.edge_roles);
    assert_eq!(plan.vertex_roles, ordinary.vertex_roles);
    assert_eq!(
        plan.output_roles.keys().cloned().collect::<Vec<_>>(),
        vec!["conformed", "faces"]
    );
    assert_eq!(plan.output_roles["faces"].len(), 16);
    assert!(out.faces.values().all(|f| f.vertices.len() == 4));
    let center = *out
        .vertices
        .iter()
        .find(|(_, p)| **p == [9., 1., 0.])
        .unwrap()
        .0;
    for face in out.faces.values() {
        for (i, _) in face
            .vertices
            .iter()
            .enumerate()
            .filter(|(_, v)| **v == center)
        {
            assert_eq!(face.corner_uvs[i], [22., 2.25]);
        }
    }
}
#[test]
fn tiny_surfaces_and_invalid_precision_resource_bounds_are_checked_atomically() {
    let source = fixture(QuadDiagonal::ZeroTwo);
    let selected = *source.faces.keys().next().unwrap();
    let mut tiny = source.clone();
    for p in tiny.vertices.values_mut() {
        *p = p.map(|x| x * 1e-9);
    }
    let (_, out) = subdivide(&tiny, vec![selected], 4);
    assert!(out.vertices.values().any(|p| p[2] > 0. && p[2] < 5e-10));
    let mut translated = source.clone();
    for p in translated.vertices.values_mut() {
        p[0] += 1_000_000.;
    }
    let before = translated.clone();
    let error = plan(
        &translated,
        &Operation::SubdivideSurfaceFaces {
            faces: vec![selected],
            segments: 3,
        },
    )
    .unwrap_err()
    .to_string();
    assert!(error.contains("f32 placement audit"));
    assert_eq!(translated, before);
    for segments in [0, 1, 33, u32::MAX] {
        assert!(
            plan(
                &source,
                &Operation::SubdivideSurfaceFaces {
                    faces: vec![selected],
                    segments
                }
            )
            .is_err()
        );
    }
    let mut invalid = source.clone();
    let vertex = invalid.faces[&selected].vertices[2];
    invalid.vertices.get_mut(&vertex).unwrap()[2] = f32::NAN;
    assert!(
        plan(
            &invalid,
            &Operation::SubdivideSurfaceFaces {
                faces: vec![selected],
                segments: 2
            }
        )
        .is_err()
    );
    let mut oversized = source.clone();
    oversized
        .vertices
        .extend((10000..26385).map(|id| (VertexId(id), [0.; 3])));
    assert!(
        plan(
            &oversized,
            &Operation::SubdivideSurfaceFaces {
                faces: vec![selected],
                segments: 2
            }
        )
        .unwrap_err()
        .to_string()
        .contains("source exceeds")
    );
    // The inclusive segment limit remains supported within result budgets.
    let all = source.faces.keys().copied().collect::<Vec<_>>();
    assert!(
        plan(
            &source,
            &Operation::SubdivideSurfaceFaces {
                faces: all,
                segments: 32
            }
        )
        .is_ok()
    );
}
