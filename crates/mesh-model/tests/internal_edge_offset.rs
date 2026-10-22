use mesh_model::*;
use std::collections::BTreeSet;

fn fixture() -> PolyMesh {
    let mut text = String::new();
    for r in [0.5, 1., 2.] {
        for [x, y] in [[-r, -r], [r, -r], [r, r], [-r, r]] {
            text.push_str(&format!("v {x} {y} 0\n"));
        }
    }
    text.push_str("f 1 2 3 4\n");
    for ring in 0..2 {
        for i in 0..4 {
            let j = (i + 1) % 4;
            text.push_str(&format!(
                "f {} {} {} {}\n",
                ring * 4 + i + 1,
                (ring + 1) * 4 + i + 1,
                (ring + 1) * 4 + j + 1,
                ring * 4 + j + 1
            ));
        }
    }
    obj::import_obj(&text, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh
}
fn radius(p: [f32; 3]) -> f32 {
    p[0].abs().max(p[1].abs())
}
fn selection(mesh: &PolyMesh, outside: bool) -> (Vec<EdgeId>, Vec<FaceId>) {
    let edges = mesh
        .edges
        .iter()
        .filter(|(_, e)| e.vertices.iter().all(|v| radius(mesh.vertices[v]) == 1.))
        .map(|(&id, _)| id)
        .collect();
    let faces = mesh
        .faces
        .iter()
        .filter(|(_, f)| {
            let radii = f
                .vertices
                .iter()
                .map(|v| radius(mesh.vertices[v]))
                .collect::<Vec<_>>();
            if outside {
                radii.contains(&1.) && radii.contains(&2.)
            } else {
                radii.contains(&0.5) && radii.contains(&1.)
            }
        })
        .map(|(&id, _)| id)
        .collect();
    (edges, faces)
}
fn operation(mesh: &PolyMesh, outside: bool, distance: f32) -> Operation {
    let (edges, side_faces) = selection(mesh, outside);
    Operation::OffsetInternalEdgeLoop {
        edges,
        side_faces,
        distance,
        miter_limit: 4.,
    }
}
fn area(mesh: &PolyMesh) -> f64 {
    mesh.faces
        .values()
        .flat_map(|f| {
            face_triangles(mesh, f).unwrap().into_iter().map(|t| {
                let p = t.map(|i| mesh.vertices[&f.vertices[i]].map(f64::from));
                ((p[1][0] - p[0][0]) * (p[2][1] - p[0][1])
                    - (p[1][1] - p[0][1]) * (p[2][0] - p[0][0]))
                    / 2.
            })
        })
        .sum()
}

#[test]
fn physical_offsets_split_existing_surface_on_either_explicit_side() {
    for (outside, target) in [(true, 1.25), (false, 0.75)] {
        let mesh = fixture();
        let before = mesh.clone();
        let (_, sides) = selection(&mesh, outside);
        let p = plan(&mesh, &operation(&mesh, outside, 0.25)).unwrap();
        let out = evaluate_reference(&p).unwrap();
        validate(&out).unwrap();
        assert_eq!(out.vertices.len(), mesh.vertices.len() + 4);
        assert_eq!(out.faces.len(), mesh.faces.len() + 4);
        assert_eq!(out.edges.len(), mesh.edges.len() + 8);
        assert_eq!(p.output_roles["strip"].len(), 4);
        assert_eq!(p.output_roles["modified"].len(), 4);
        assert_eq!(p.edge_roles["root"].len(), 4);
        assert_eq!(p.edge_roles["loop"].len(), 4);
        for v in &p.vertex_roles["loop"] {
            let q = out.vertices[v];
            assert_eq!(q[0].abs(), target);
            assert_eq!(q[1].abs(), target);
            assert_eq!(q[2], 0.);
        }
        for (&id, &q) in &mesh.vertices {
            assert_eq!(out.vertices[&id], q);
        }
        for (&id, f) in &mesh.faces {
            if !sides.contains(&id) {
                assert_eq!(out.faces[&id], *f);
            }
        }
        assert_eq!(area(&out), 16.);
        for id in &p.edge_roles["loop"] {
            let e = &out.edges[id];
            assert_eq!(
                out.faces
                    .values()
                    .filter(|f| e.vertices.iter().all(|v| f.vertices.contains(v)))
                    .count(),
                2
            );
        }
        for role in ["strip", "modified"] {
            for id in &p.output_roles[role] {
                assert_eq!(out.faces[id].vertices.len(), 4);
                assert_eq!(p.provenance[id].len(), 1);
                assert!(sides.contains(&p.provenance[id][0]));
            }
        }
        assert_eq!(mesh, before);
        // The remaining collar is a valid continuation side for the newly cut loop.
        let next = plan(
            &out,
            &Operation::OffsetInternalEdgeLoop {
                edges: p.edge_roles["loop"].clone(),
                side_faces: p.output_roles["modified"].clone(),
                distance: 0.125,
                miter_limit: 4.,
            },
        )
        .unwrap();
        assert_eq!(area(&evaluate_reference(&next).unwrap()), 16.);
    }
}

#[test]
fn selection_order_and_stored_endpoint_order_do_not_change_result() {
    let mesh = fixture();
    let a = operation(&mesh, true, 0.25);
    let mut b = a.clone();
    if let Operation::OffsetInternalEdgeLoop {
        edges, side_faces, ..
    } = &mut b
    {
        edges.reverse();
        side_faces.rotate_left(1);
    }
    assert_eq!(
        evaluate_reference(&plan(&mesh, &a).unwrap()).unwrap(),
        evaluate_reference(&plan(&mesh, &b).unwrap()).unwrap()
    );
    let mut reversed = mesh.clone();
    for e in reversed.edges.values_mut() {
        e.vertices.reverse();
    }
    let out = evaluate_reference(&plan(&reversed, &b).unwrap()).unwrap();
    for p in out.vertices.values().filter(|p| radius(**p) == 1.25) {
        assert_eq!(p[0].abs(), 1.25);
        assert_eq!(p[1].abs(), 1.25);
    }
}

#[test]
fn fields_sample_each_source_rail_and_preserve_seams_creases_material_and_shading() {
    let mut mesh = fixture();
    for (&id, f) in &mut mesh.faces {
        f.material = id.0 as u32;
        f.shading = FaceShading::Smooth;
        f.corner_uvs = f
            .vertices
            .iter()
            .map(|v| {
                let q = mesh.vertices[v];
                [q[0], q[1]]
            })
            .collect();
        mesh.game_attributes.uv1.insert(
            id,
            f.corner_uvs
                .iter()
                .map(|q| [q[0] * 2., q[1] * 3.])
                .collect(),
        );
        mesh.game_attributes.colors.insert(
            id,
            f.vertices
                .iter()
                .map(|v| {
                    let q = mesh.vertices[v];
                    [q[0] / 4. + 0.5, q[1] / 4. + 0.5, 0.25, 1.]
                })
                .collect(),
        );
    }
    for e in mesh.edges.values_mut() {
        e.seam = true;
        e.crease = 0.375;
    }
    let p = plan(&mesh, &operation(&mesh, true, 0.25)).unwrap();
    let out = evaluate_reference(&p).unwrap();
    for role in ["strip", "modified"] {
        for id in &p.output_roles[role] {
            let f = &out.faces[id];
            let parent = &mesh.faces[&p.provenance[id][0]];
            assert_eq!(f.material, parent.material);
            assert_eq!(f.shading, parent.shading);
            for (i, v) in f.vertices.iter().enumerate() {
                let q = out.vertices[v];
                assert_eq!(f.corner_uvs[i], [q[0], q[1]]);
                assert_eq!(out.game_attributes.uv1[id][i], [q[0] * 2., q[1] * 3.]);
                assert_eq!(
                    out.game_attributes.colors[id][i],
                    [q[0] / 4. + 0.5, q[1] / 4. + 0.5, 0.25, 1.]
                );
            }
        }
    }
    let loop_ids = p.edge_roles["loop"]
        .iter()
        .copied()
        .collect::<BTreeSet<_>>();
    for (&id, e) in &out.edges {
        if loop_ids.contains(&id) {
            assert!(!e.seam);
            assert_eq!(e.crease, 0.);
        } else {
            assert!(e.seam);
            assert_eq!(e.crease, 0.375);
        }
    }
    for (&id, f) in &mesh.faces {
        if out.faces.contains_key(&id) {
            assert_eq!(out.faces[&id], *f);
            assert_eq!(
                out.game_attributes.colors[&id],
                mesh.game_attributes.colors[&id]
            );
        }
    }
}

#[test]
fn unsupported_parameters_sides_and_collapsed_offsets_reject_atomically() {
    let mesh = fixture();
    let before = mesh.clone();
    for d in [0., -0.1, f32::NAN, f32::INFINITY, 1., 1.1] {
        assert!(
            plan(&mesh, &operation(&mesh, true, d)).is_err(),
            "distance {d}"
        );
    }
    assert!(plan(&mesh, &operation(&mesh, false, 0.5)).is_err());
    for limit in [0.99, 1., 65., f32::NAN, f32::INFINITY] {
        let mut op = operation(&mesh, true, 0.25);
        if let Operation::OffsetInternalEdgeLoop { miter_limit, .. } = &mut op {
            *miter_limit = limit;
        }
        assert!(plan(&mesh, &op).is_err());
    }
    for variant in 0..7 {
        let mut op = operation(&mesh, true, 0.25);
        if let Operation::OffsetInternalEdgeLoop {
            edges, side_faces, ..
        } = &mut op
        {
            match variant {
                0 => {
                    edges.pop();
                }
                1 => {
                    edges[0] = edges[1];
                }
                2 => {
                    edges[0] = EdgeId(u64::MAX);
                }
                3 => {
                    side_faces.pop();
                }
                4 => {
                    side_faces[0] = side_faces[1];
                }
                5 => {
                    side_faces[0] = FaceId(u64::MAX);
                }
                _ => {
                    side_faces[0] = selection(&mesh, false).1[0];
                }
            }
        }
        assert!(plan(&mesh, &op).is_err(), "variant {variant}");
    }
    assert_eq!(mesh, before);
}

#[test]
fn skewed_collar_rails_and_nonplanar_quads_are_explicitly_unsupported() {
    let mut skewed = fixture();
    for p in skewed.vertices.values_mut() {
        if radius(*p) == 2. {
            p[0] += 0.25;
        }
    }
    validate(&skewed).unwrap();
    let error = plan(&skewed, &operation(&skewed, true, 0.25)).unwrap_err();
    // Select using the original topology: the changed outer coordinates remain side faces.
    assert!(!error.to_string().is_empty());
    let source = fixture();
    let (edges, side_faces) = selection(&source, true);
    let error = plan(
        &skewed,
        &Operation::OffsetInternalEdgeLoop {
            edges,
            side_faces,
            distance: 0.25,
            miter_limit: 4.,
        },
    )
    .unwrap_err();
    assert!(error.to_string().contains("collar rail"), "{error}");
    let mut mesh = fixture();
    for p in mesh.vertices.values_mut() {
        if radius(*p) == 2. {
            p[2] = 0.1;
        }
    }
    for f in mesh.faces.values_mut() {
        f.quad_diagonal = Some(QuadDiagonal::ZeroTwo);
    }
    assert!(
        plan(&mesh, &operation(&mesh, true, 0.25))
            .unwrap_err()
            .to_string()
            .contains("planar quads")
    );
}

#[test]
fn oblique_surface_and_reversed_winding_keep_physical_distance() {
    for reverse in [false, true] {
        let mut mesh = fixture();
        if reverse {
            for f in mesh.faces.values_mut() {
                f.vertices.reverse();
                f.corner_uvs.reverse();
            }
        }
        for p in mesh.vertices.values_mut() {
            let y = p[1];
            p[1] = y * 0.6;
            p[2] = y * 0.8;
        }
        // IDs remain revision scoped, obtained before transforming coordinates.
        let (edges, side_faces) = selection(&fixture(), true);
        let p = plan(
            &mesh,
            &Operation::OffsetInternalEdgeLoop {
                edges,
                side_faces,
                distance: 0.25,
                miter_limit: 4.,
            },
        )
        .unwrap();
        let out = evaluate_reference(&p).unwrap();
        for v in &p.vertex_roles["loop"] {
            let q = out.vertices[v];
            assert!((q[0].abs() - 1.25).abs() < 1e-6);
            assert!((q[1].abs() - 0.75).abs() < 1e-6);
            assert!((q[2].abs() - 1.).abs() < 1e-6);
        }
    }
}

#[test]
fn final_feature_precision_and_budget_failures_leave_source_untouched() {
    let source = fixture();
    let (edges, side_faces) = selection(&source, true);
    for (offset, distance) in [
        (0., f32::MIN_POSITIVE),
        (1_000_000., 0.1),
        (1000., 1. - 1. / 262_144.),
    ] {
        let mut mesh = source.clone();
        for p in mesh.vertices.values_mut() {
            p[0] += offset;
        }
        let before = mesh.clone();
        let error = plan(
            &mesh,
            &Operation::OffsetInternalEdgeLoop {
                edges: edges.clone(),
                side_faces: side_faces.clone(),
                distance,
                miter_limit: 4.,
            },
        )
        .unwrap_err();
        assert!(
            error.to_string().contains("conditioning") || error.to_string().contains("f32"),
            "{error}"
        );
        assert_eq!(mesh, before);
    }
    let mut mesh = source.clone();
    let f = mesh.faces.values().next().unwrap().clone();
    for i in 0..300 {
        let mut f = f.clone();
        f.vertices = vec![VertexId(1); 64];
        f.corner_uvs = vec![[0.; 2]; 64];
        mesh.faces.insert(FaceId(10000 + i), f);
    }
    assert!(
        plan(
            &mesh,
            &Operation::OffsetInternalEdgeLoop {
                edges,
                side_faces,
                distance: 0.25,
                miter_limit: 4.
            }
        )
        .unwrap_err()
        .to_string()
        .contains("16384 triangles")
    );
}

#[test]
fn triangular_loop_has_true_distance_on_non_axis_aligned_edges() {
    let mesh = obj::import_obj("v 0 0 0\nv 4 0 0\nv 0 3 0\nv -1 -1 0\nv 7 -1 0\nv -1 5 0\nf 1 2 3\nf 1 4 5 2\nf 2 5 6 3\nf 3 6 4 1\n",&obj::ImportOptions::default(),1).unwrap().mesh;
    let center = mesh
        .faces
        .iter()
        .find(|(_, f)| f.vertices.len() == 3)
        .unwrap();
    let roots = center.1.vertices.iter().copied().collect::<BTreeSet<_>>();
    let edges = mesh
        .edges
        .iter()
        .filter(|(_, e)| e.vertices.iter().all(|v| roots.contains(v)))
        .map(|(&id, _)| id)
        .collect();
    let side_faces = mesh
        .faces
        .keys()
        .copied()
        .filter(|id| *id != *center.0)
        .collect();
    let p = plan(
        &mesh,
        &Operation::OffsetInternalEdgeLoop {
            edges,
            side_faces,
            distance: 0.25,
            miter_limit: 4.,
        },
    )
    .unwrap();
    let out = evaluate_reference(&p).unwrap();
    let points = p.vertex_roles["loop"]
        .iter()
        .map(|v| out.vertices[v])
        .collect::<Vec<_>>();
    for expected in [[-0.25, -0.25, 0.], [4.75, -0.25, 0.], [-0.25, 3.5, 0.]] {
        assert!(points.contains(&expected), "{points:?}");
    }
    // Original sloped line is 3x+4y=12; its new parallel has signed distance 0.25.
    for point in [[4.75, -0.25], [-0.25, 3.5]] {
        assert_eq!((3. * point[0] + 4. * point[1] - 12.) / 5., 0.25);
    }
    assert_eq!(area(&mesh), 24.);
    assert_eq!(area(&out), 24.);
}

#[test]
fn boundary_and_open_loop_inputs_reject() {
    let mesh = fixture();
    let (_, side_faces) = selection(&mesh, true);
    let edges = mesh
        .edges
        .iter()
        .filter(|(_, e)| e.vertices.iter().all(|v| radius(mesh.vertices[v]) == 2.))
        .map(|(&id, _)| id)
        .collect();
    let error = plan(
        &mesh,
        &Operation::OffsetInternalEdgeLoop {
            edges,
            side_faces,
            distance: 0.25,
            miter_limit: 4.,
        },
    )
    .unwrap_err();
    assert!(
        error.to_string().contains("internal oriented manifold"),
        "{error}"
    );
    let (mut edges, mut side_faces) = selection(&mesh, true);
    let removed = mesh.edges[&edges.pop().unwrap()].vertices;
    let remove = side_faces
        .iter()
        .position(|f| removed.iter().all(|v| mesh.faces[f].vertices.contains(v)))
        .unwrap();
    side_faces.remove(remove);
    let error = plan(
        &mesh,
        &Operation::OffsetInternalEdgeLoop {
            edges,
            side_faces,
            distance: 0.25,
            miter_limit: 4.,
        },
    )
    .unwrap_err();
    assert!(error.to_string().contains("closed loop"), "{error}");
}
