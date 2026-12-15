use mesh_model::*;
use std::collections::BTreeSet;

// The source diagonal joins (-1,0,0) to (1,0,0); the alternate
// diagonal joins (0,1,h) to (0,-1,h). Their common-chart crossing
// differs in height by exactly h, independently of the planner.
fn fixture(height: f32) -> PolyMesh {
    mesh(
        &[
            [-1., 0., 0.],
            [1., 0., 0.],
            [0., 1., height],
            [0., -1., height],
            [4., 0., 0.],
            [5., 0., 0.],
            [4., 1., 0.],
        ],
        &[[1, 2, 3], [2, 1, 4], [5, 6, 7]],
    )
}
fn mesh(points: &[[f32; 3]], triangles: &[[u64; 3]]) -> PolyMesh {
    let mut m = PolyMesh::default();
    for (i, &p) in points.iter().enumerate() {
        m.vertices.insert(VertexId(i as u64 + 1), p);
    }
    m.next_id = points.len() as u64 + 1;
    for triangle in triangles {
        let id = FaceId(m.next_id);
        m.next_id += 1;
        let vertices = triangle.map(VertexId).to_vec();
        let uv: Vec<_> = vertices
            .iter()
            .map(|v| {
                let p = m.vertices[v];
                [p[0], p[1]]
            })
            .collect();
        m.game_attributes
            .uv1
            .insert(id, uv.iter().map(|p| [p[0] + 2., p[1] - 2.]).collect());
        // A non-affine corner field is deliberate: interpolation changes, but
        // every retained corner must preserve its exact original sample.
        m.game_attributes.colors.insert(
            id,
            vertices
                .iter()
                .map(|v| [v.0 as f32 / 10., (v.0 % 3) as f32 / 3., 0.5, 1.])
                .collect(),
        );
        m.faces.insert(
            id,
            PolyFace {
                vertices,
                corner_uvs: uv,
                material: 2,
                shading: FaceShading::Smooth,
                quad_diagonal: None,
                hole_starts: vec![],
                hole_names: vec![],
            },
        );
    }
    let pairs: BTreeSet<_> = m
        .faces
        .values()
        .flat_map(|f| {
            f.boundary_corner_pairs()
                .unwrap()
                .into_iter()
                .map(|(i, j)| {
                    let mut pair = [f.vertices[i], f.vertices[j]];
                    pair.sort();
                    pair
                })
        })
        .collect();
    for vertices in pairs {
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
fn edge(m: &PolyMesh, a: u64, b: u64) -> EdgeId {
    *m.edges
        .iter()
        .find(|(_, e)| e.vertices.contains(&VertexId(a)) && e.vertices.contains(&VertexId(b)))
        .unwrap()
        .0
}
fn rotate(m: &PolyMesh, deviation: f32, angle: f32) -> Result<OperationPlan, ModelError> {
    plan(
        m,
        &Operation::RotateTriangleEdge {
            edge: edge(m, 1, 2),
            max_deviation: deviation,
            max_normal_angle_degrees: angle,
        },
    )
}
fn rejected(m: &PolyMesh, deviation: f32, angle: f32) {
    let before = m.clone();
    assert!(rotate(m, deviation, angle).is_err());
    assert_eq!(m, &before);
}

#[test]
fn noncoplanar_rotation_has_independent_interior_bound_and_retains_exact_fields() {
    let mut source = fixture(0.25);
    let protected_boundary = edge(&source, 1, 3);
    source.edges.get_mut(&protected_boundary).unwrap().seam = true;
    source.edges.get_mut(&protected_boundary).unwrap().crease = 0.75;
    // All vertices are unchanged by rotation, yet the midpoint of the new
    // diagonal is 0.25 above the old surface. A vertex-only audit would miss it.
    rejected(&source, 0., 90.);
    rejected(&source, 0.249, 90.);
    let p = rotate(&source, 0.251, 90.).unwrap();
    let out = evaluate_reference(&p).unwrap();
    validate(&out).unwrap();
    assert_eq!(source.vertices, out.vertices);
    let parents: Vec<_> = source.faces.keys().copied().take(2).collect();
    let outside = *source.faces.keys().last().unwrap();
    assert_eq!(p.output_roles["faces"], parents);
    assert_eq!(out.faces[&outside], source.faces[&outside]);
    assert_eq!(
        out.game_attributes.uv1[&outside],
        source.game_attributes.uv1[&outside]
    );
    assert_eq!(
        out.game_attributes.colors[&outside],
        source.game_attributes.colors[&outside]
    );
    let rotated = p.edge_roles["rotated"][0];
    assert_eq!(rotated, edge(&out, 3, 4));
    assert!(!out.edges.contains_key(&edge(&source, 1, 2)));
    for (&id, e) in &source.edges {
        if id != edge(&source, 1, 2) {
            assert_eq!(out.edges[&id], *e);
        }
    }
    for id in parents.iter().copied() {
        assert_eq!(p.provenance[&id], parents);
        let f = &out.faces[&id];
        assert_eq!(f.shading, FaceShading::Smooth);
        assert_eq!(f.material, 2);
        for (i, v) in f.vertices.iter().enumerate() {
            let (&original_id, original) = source
                .faces
                .iter()
                .find(|(_, f)| f.vertices.contains(v))
                .unwrap();
            let j = original.vertices.iter().position(|x| x == v).unwrap();
            assert_eq!(
                f.corner_uvs[i].map(f32::to_bits),
                original.corner_uvs[j].map(f32::to_bits)
            );
            assert_eq!(
                out.game_attributes.uv1[&id][i].map(f32::to_bits),
                source.game_attributes.uv1[&original_id][j].map(f32::to_bits)
            );
            assert_eq!(
                out.game_attributes.colors[&id][i].map(f32::to_bits),
                source.game_attributes.colors[&original_id][j].map(f32::to_bits)
            );
        }
    }
    assert!(
        plan(
            &source,
            &Operation::EdgeFlip {
                edge: edge(&source, 1, 2)
            }
        )
        .is_err()
    );
}

#[test]
fn zero_bounds_accept_an_exact_planar_chart() {
    let source = fixture(0.);
    let p = rotate(&source, 0., 0.).unwrap();
    assert_eq!(evaluate_reference(&p).unwrap().vertices, source.vertices);
}

#[test]
fn normal_bound_covers_every_overlapping_triangle_pair() {
    let source = fixture(0.25);
    // Source normals are proportional to (0,+/-h,1), result normals to
    // (+/-h,0,1); every common-refinement angle is acos(1/(1+h*h)).
    let angle = (1.0_f64 / (1. + 0.25 * 0.25)).acos().to_degrees() as f32;
    rejected(&source, 0.3, angle - 0.01);
    rotate(&source, 0.3, angle + 0.01).unwrap();
}

#[test]
fn discontinuities_presence_material_shading_and_protection_reject() {
    let original = fixture(0.25);
    let second = *original.faces.keys().nth(1).unwrap();
    for channel in 0..8 {
        let mut m = original.clone();
        match channel {
            0 => m.faces.get_mut(&second).unwrap().corner_uvs[0][0] += 0.25,
            1 => m.game_attributes.uv1.get_mut(&second).unwrap()[0][0] += 0.25,
            2 => m.game_attributes.colors.get_mut(&second).unwrap()[0][0] += 0.25,
            3 => {
                m.game_attributes.uv1.remove(&second);
            }
            4 => {
                m.game_attributes.colors.remove(&second);
            }
            5 => m.faces.get_mut(&second).unwrap().material += 1,
            6 => m.faces.get_mut(&second).unwrap().shading = FaceShading::Flat,
            _ => {
                let id = edge(&m, 1, 2);
                m.edges.get_mut(&id).unwrap().seam = true;
            }
        }
        rejected(&m, 1., 180.);
    }
    let mut m = original;
    let id = edge(&m, 1, 2);
    m.edges.get_mut(&id).unwrap().crease = 0.01;
    rejected(&m, 1., 180.);
}

#[test]
fn concave_and_folded_charts_reject() {
    // The first pair has an interior boundary corner. Both source triangles
    // remain valid, but their alternate diagonal lies outside the disk.
    let concave = mesh(
        &[[0., 0., 0.], [2., 0., 0.], [1., 1., 0.], [-2., -1., 0.]],
        &[[1, 2, 3], [2, 1, 4]],
    );
    rejected(&concave, 10., 180.);
    // Folding one face over the other must fail before any publication.
    let mut folded = fixture(0.);
    folded.vertices.insert(VertexId(4), [0., 0.5, 0.]);
    rejected(&folded, 10., 180.);
    // An embedded, strongly bent disk also exceeds the explicit acute-fold
    // restriction even though an average-normal graph chart can exist.
    let bent = mesh(
        &[[-1., 0., 0.], [1., 0., 0.], [0., 1., 0.], [0., 0.5, 1.]],
        &[[1, 2, 3], [2, 1, 4]],
    );
    rejected(&bent, 10., 180.);
}

#[test]
fn existing_alternate_diagonal_rejects() {
    // A closed oriented tetrahedron has connected vertex fans and already
    // contains the proposed alternate edge (3,4) on its opposite two faces.
    let source = mesh(
        &[[-1., 0., 0.], [1., 0., 0.], [0., 1., 0.25], [0., -1., 0.25]],
        &[[1, 2, 3], [2, 1, 4], [3, 2, 4], [1, 3, 4]],
    );
    rejected(&source, 10., 180.);
}

#[test]
fn full_candidate_intersection_with_outside_surface_rejects() {
    // This triangle is wholly above the original tent's central region, but
    // the rotated tent passes through it. It shares no topology with the pair.
    let source = mesh(
        &[
            [-1., 0., 0.],
            [1., 0., 0.],
            [0., 1., 0.25],
            [0., -1., 0.25],
            [-0.4, -0.1, 0.2],
            [0.4, -0.1, 0.2],
            [0., 0.1, 0.2],
        ],
        &[[1, 2, 3], [2, 1, 4], [5, 6, 7]],
    );
    rejected(&source, 0.3, 90.);
}

#[test]
fn invalid_shape_bounds_reject_without_mutation() {
    let source = fixture(0.25);
    for (distance, angle) in [
        (-1., 90.),
        (f32::NAN, 90.),
        (f32::INFINITY, 90.),
        (1., -1.),
        (1., 181.),
        (1., f32::NAN),
    ] {
        rejected(&source, distance, angle);
    }
}
