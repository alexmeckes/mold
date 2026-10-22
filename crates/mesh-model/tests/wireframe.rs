use mesh_model::*;
use std::collections::{BTreeMap, BTreeSet};

fn eval(source: &PolyMesh, operation: Operation) -> PolyMesh {
    evaluate_reference(&plan(source, &operation).unwrap()).unwrap()
}
fn plane() -> PolyMesh {
    eval(
        &PolyMesh::default(),
        Operation::Primitive(Primitive::Plane { size: [2., 2.] }),
    )
}
fn grid() -> PolyMesh {
    let m = plane();
    eval(
        &m,
        Operation::SubdivideFaces {
            faces: m.faces.keys().copied().collect(),
            segments: 2,
        },
    )
}
fn operation(m: &PolyMesh, width: f32, thickness: f32) -> Operation {
    Operation::Wireframe {
        faces: m.faces.keys().copied().collect(),
        width,
        thickness,
    }
}
fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 2e-5, "{a} != {b}");
}
fn volume(m: &PolyMesh) -> f64 {
    m.faces
        .values()
        .flat_map(|f| {
            face_triangles(m, f)
                .unwrap()
                .into_iter()
                .map(move |t| t.map(|i| m.vertices[&f.vertices[i]].map(f64::from)))
        })
        .map(|[a, b, c]| {
            (a[0] * (b[1] * c[2] - b[2] * c[1])
                + a[1] * (b[2] * c[0] - b[0] * c[2])
                + a[2] * (b[0] * c[1] - b[1] * c[0]))
                / 6.
        })
        .sum()
}
fn closed_connected(m: &PolyMesh) {
    let mut incidence = BTreeMap::<[VertexId; 2], Vec<(FaceId, VertexId, VertexId)>>::new();
    for (&id, f) in &m.faces {
        for (i, j) in f.boundary_corner_pairs().unwrap() {
            let [a, b] = [f.vertices[i], f.vertices[j]];
            let pair = if a < b { [a, b] } else { [b, a] };
            incidence.entry(pair).or_default().push((id, a, b));
        }
    }
    for entries in incidence.values() {
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].1, entries[1].2);
        assert_eq!(entries[0].2, entries[1].1);
    }
    let seed = *m.faces.keys().next().unwrap();
    let mut seen = BTreeSet::from([seed]);
    let mut pending = vec![seed];
    while let Some(id) = pending.pop() {
        for entries in incidence.values() {
            if entries.iter().any(|e| e.0 == id) {
                for e in entries {
                    if seen.insert(e.0) {
                        pending.push(e.0);
                    }
                }
            }
        }
    }
    assert_eq!(seen.len(), m.faces.len());
    validate(m).unwrap();
}
fn author(m: &mut PolyMesh) {
    for (&id, f) in &mut m.faces {
        f.material = 7;
        f.shading = FaceShading::default();
        // World-affine channels give an independent interpolation oracle.
        f.corner_uvs = f
            .vertices
            .iter()
            .map(|v| [m.vertices[v][0], m.vertices[v][1]])
            .collect();
        m.game_attributes.uv1.insert(
            id,
            f.corner_uvs
                .iter()
                .map(|uv| [uv[0] * 0.5, uv[1] * 0.25])
                .collect(),
        );
        m.game_attributes.colors.insert(
            id,
            f.corner_uvs
                .iter()
                .map(|uv| [0.5 + uv[0] * 0.25, 0.5 + uv[1] * 0.25, 0.75, 1.])
                .collect(),
        );
    }
    for e in m.edges.values_mut() {
        e.crease = 0.375;
        e.seam = true;
    }
}
#[test]
fn single_face_has_exact_aperture_perimeter_volume_and_winding() {
    let m = plane();
    let p = plan(&m, &operation(&m, 0.25, 0.5)).unwrap();
    let out = evaluate_reference(&p).unwrap();
    // 2x2 outer square minus 1.5x1.5 hole, 0.5 depth.
    close(volume(&out), (4. - 1.5 * 1.5) * 0.5);
    assert_eq!(p.output_roles["front"].len(), 4);
    assert_eq!(p.output_roles["back"].len(), 4);
    assert_eq!(p.output_roles["outer_walls"].len(), 4);
    assert_eq!(p.output_roles["aperture_walls"].len(), 4);
    assert_eq!(p.output_roles["wireframe"].len(), 16);
    assert_eq!(p.edge_roles["outer_perimeter"].len(), 8);
    assert_eq!(p.edge_roles["apertures"].len(), 8);
    for id in &p.output_roles["aperture_walls"] {
        for v in &out.faces[id].vertices {
            let [x, y, z] = out.vertices[v];
            close(f64::from(x.abs()), 0.75);
            close(f64::from(y.abs()), 0.75);
            close(f64::from(z.abs()), 0.25);
        }
    }
    closed_connected(&out);
}
#[test]
fn planar_quad_grid_is_one_solid_with_uniform_internal_and_outer_bars() {
    let m = grid();
    let before = m.clone();
    let p = plan(&m, &operation(&m, 0.2, 0.3)).unwrap();
    let out = evaluate_reference(&p).unwrap();
    // Four apertures: each cell loses 0.2 at the outer edge and 0.1 at shared edges.
    close(volume(&out), (4. - 4. * 0.7 * 0.7) * 0.3);
    assert_eq!(p.output_roles["front"].len(), 16);
    assert_eq!(p.output_roles["aperture_walls"].len(), 16);
    assert_eq!(p.output_roles["outer_walls"].len(), 8);
    for id in &p.edge_roles["apertures"] {
        let [a, b] = out.edges[id].vertices.map(|v| out.vertices[&v]);
        let length = a
            .iter()
            .zip(b)
            .map(|(a, b)| f64::from(*a - b).powi(2))
            .sum::<f64>()
            .sqrt();
        close(length, 0.7);
    }
    // The central grid vertex is shared by all four front/back face strips.
    for side in ["front", "back"] {
        let center = p.vertex_roles[side]
            .iter()
            .filter(|v| out.vertices[v][0] == 0. && out.vertices[v][1] == 0.)
            .collect::<Vec<_>>();
        assert_eq!(center.len(), 1);
        assert_eq!(
            p.output_roles[side]
                .iter()
                .filter(|id| out.faces[id].vertices.contains(center[0]))
                .count(),
            8
        );
    }
    closed_connected(&out);
    assert_eq!(m, before);
}
#[test]
fn affine_channels_material_and_original_edge_policies_transfer_explicitly() {
    let mut m = grid();
    author(&mut m);
    let p = plan(&m, &operation(&m, 0.2, 0.3)).unwrap();
    let out = evaluate_reference(&p).unwrap();
    for side in ["front", "back"] {
        for id in &p.output_roles[side] {
            let f = &out.faces[id];
            assert_eq!(f.material, 7);
            assert_eq!(p.provenance[id].len(), 1);
            for (i, v) in f.vertices.iter().enumerate() {
                let [x, y, _] = out.vertices[v];
                close(f64::from(f.corner_uvs[i][0]), f64::from(x));
                close(f64::from(f.corner_uvs[i][1]), f64::from(y));
                close(
                    f64::from(out.game_attributes.uv1[id][i][0]),
                    f64::from(x) * 0.5,
                );
                close(
                    f64::from(out.game_attributes.colors[id][i][1]),
                    0.5 + f64::from(y) * 0.25,
                );
            }
        }
    }
    for id in &p.output_roles["walls"] {
        assert_eq!(out.faces[id].material, 7);
        assert_eq!(
            out.faces[id].corner_uvs,
            vec![[0., 0.], [1., 0.], [1., 1.], [0., 1.]]
        );
        assert_eq!(out.game_attributes.uv1[id], out.faces[id].corner_uvs);
        assert_eq!(
            out.game_attributes.colors[id][0],
            out.game_attributes.colors[id][3]
        );
        assert_eq!(
            out.game_attributes.colors[id][1],
            out.game_attributes.colors[id][2]
        );
    }
    for id in &p.edge_roles["outer_perimeter"] {
        assert_eq!(out.edges[id].crease, 0.375);
        assert!(out.edges[id].seam);
    }
    closed_connected(&out);
}
#[test]
fn triangulated_and_convex_polygon_inputs_work_in_an_arbitrary_plane() {
    let m = plane();
    let ids = m.faces.keys().copied().collect();
    let m = eval(&m, Operation::TriangulateFaces { faces: ids });
    let m = eval(
        &m,
        Operation::Transform {
            vertices: m.vertices.keys().copied().collect(),
            matrix: [[0., 0., 1.], [1., 0., 0.], [0., 1., 0.]],
            offset: [0., 0.25, 0.25],
        },
    );
    let p = plan(&m, &operation(&m, 0.1, 0.25)).unwrap();
    let out = evaluate_reference(&p).unwrap();
    assert_eq!(p.output_roles["aperture_walls"].len(), 6);
    closed_connected(&out);
    assert!(volume(&out) > 0.);
    for v in &p.vertex_roles["front"] {
        close(f64::from(out.vertices[v][0]), 0.125);
    }
    let m = eval(
        &PolyMesh::default(),
        Operation::Primitive(Primitive::Profile {
            profile: Profile {
                outer: ProfileShape::Polygon {
                    points: vec![[0., 0.], [2., 0.], [3., 1.], [2., 2.], [0., 2.]],
                },
                holes: vec![],
            },
        }),
    );
    let out = eval(&m, operation(&m, 0.1, 0.2));
    closed_connected(&out);
}
#[test]
fn rejected_inputs_are_atomic_and_budgeted() {
    let m = grid();
    let before = m.clone();
    let ids = m.faces.keys().copied().collect::<Vec<_>>();
    let mut ops = vec![
        operation(&m, 0., 0.1),
        operation(&m, 0.1, 0.),
        operation(&m, f32::NAN, 0.1),
        operation(&m, 2., 0.1),
        operation(&m, 0.1, f32::INFINITY),
    ];
    ops.push(Operation::Wireframe {
        faces: vec![ids[0]],
        width: 0.1,
        thickness: 0.1,
    });
    ops.push(Operation::Wireframe {
        faces: vec![ids[0], ids[0]],
        width: 0.1,
        thickness: 0.1,
    });
    ops.push(Operation::Wireframe {
        faces: vec![FaceId(u64::MAX)],
        width: 0.1,
        thickness: 0.1,
    });
    for op in ops {
        assert!(plan(&m, &op).is_err(), "{op:?}");
        assert_eq!(m, before);
    }
    let cube = eval(
        &PolyMesh::default(),
        Operation::Primitive(Primitive::Box { size: [2.; 3] }),
    );
    assert!(plan(&cube, &operation(&cube, 0.1, 0.1)).is_err());
    let concave = eval(
        &PolyMesh::default(),
        Operation::Primitive(Primitive::Profile {
            profile: Profile {
                outer: ProfileShape::Polygon {
                    points: vec![[0., 0.], [3., 0.], [3., 1.], [1., 1.], [1., 3.], [0., 3.]],
                },
                holes: vec![],
            },
        }),
    );
    assert!(plan(&concave, &operation(&concave, 0.1, 0.1)).is_err());
    let mut huge = PolyMesh::default();
    for i in 0..300 {
        huge.faces.insert(
            FaceId(i + 1),
            PolyFace {
                vertices: (0..64).map(VertexId).collect(),
                corner_uvs: vec![[0.; 2]; 64],
                material: 0,
                quad_diagonal: None,
                shading: Default::default(),
                hole_starts: vec![],
                hole_names: vec![],
            },
        );
    }
    assert!(
        plan(&huge, &operation(&huge, 0.1, 0.1))
            .unwrap_err()
            .to_string()
            .contains("2048 selected corners")
    );
    assert!(
        plan(
            &huge,
            &Operation::Wireframe {
                faces: vec![FaceId(1)],
                width: 0.1,
                thickness: 0.1
            }
        )
        .unwrap_err()
        .to_string()
        .contains("16384 triangle planning bound")
    );
}
#[test]
fn tiny_features_far_from_origin_reject_precision_loss() {
    let m = plane();
    let m = eval(
        &m,
        Operation::Transform {
            vertices: m.vertices.keys().copied().collect(),
            matrix: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
            offset: [1_000_000., 0., 0.],
        },
    );
    assert!(
        plan(&m, &operation(&m, 0.01, 0.01))
            .unwrap_err()
            .to_string()
            .contains("dimension-relative")
    );
}
#[test]
fn retained_disconnected_geometry_is_exact_and_candidate_collisions_reject() {
    let base = plane();
    // AppendProfile supplies a separate surface without guessing entity IDs.
    let source = eval(
        &base,
        Operation::AppendProfile {
            profile: Profile {
                outer: ProfileShape::Rectangle {
                    center: [5., 0.],
                    size: [1., 1.],
                },
                holes: vec![],
            },
        },
    );
    let op = Operation::Wireframe {
        faces: base.faces.keys().copied().collect(),
        width: 0.2,
        thickness: 0.4,
    };
    let p = plan(&source, &op).unwrap();
    let out = evaluate_reference(&p).unwrap();
    for (&id, f) in &source.faces {
        if !base.faces.contains_key(&id) {
            assert_eq!(out.faces[&id], *f);
            for v in &f.vertices {
                assert_eq!(out.vertices[v], source.vertices[v]);
            }
        }
    }
    let extra = source
        .vertices
        .keys()
        .filter(|v| !base.vertices.contains_key(v))
        .copied()
        .collect();
    // Move the separate surface just above the original plane and across the rim.
    let obstacle = eval(
        &source,
        Operation::Transform {
            vertices: extra,
            matrix: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
            offset: [-4., 0., 0.1],
        },
    );
    let before = obstacle.clone();
    assert!(plan(&obstacle, &op).is_err());
    assert_eq!(obstacle, before);
}

#[test]
fn acute_and_nearly_straight_miters_reject_bad_conditioning() {
    for points in [
        vec![[0., 0.], [1., 0.], [0., 0.00001]],
        vec![[0., 0.], [2., 0.], [1., 0.00001]],
    ] {
        let source = eval(
            &PolyMesh::default(),
            Operation::Primitive(Primitive::Profile {
                profile: Profile {
                    outer: ProfileShape::Polygon { points },
                    holes: vec![],
                },
            }),
        );
        let before = source.clone();
        let error = plan(&source, &operation(&source, 0.0000001, 0.1))
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("miter") || error.contains("conditioned"),
            "{error}"
        );
        assert_eq!(source, before);
    }
}

#[test]
fn holed_faces_and_disconnected_selection_reject_and_mixed_channels_follow_owner() {
    let ring = eval(
        &PolyMesh::default(),
        Operation::Primitive(Primitive::Profile {
            profile: Profile {
                outer: ProfileShape::Rectangle {
                    center: [0., 0.],
                    size: [4., 4.],
                },
                holes: vec![ProfileHole {
                    name: "opening".into(),
                    shape: ProfileShape::Rectangle {
                        center: [0., 0.],
                        size: [1., 1.],
                    },
                }],
            },
        }),
    );
    assert!(
        plan(&ring, &operation(&ring, 0.1, 0.1))
            .unwrap_err()
            .to_string()
            .contains("unholed")
    );
    let m = plane();
    let separated = eval(
        &m,
        Operation::AppendProfile {
            profile: Profile {
                outer: ProfileShape::Rectangle {
                    center: [5., 0.],
                    size: [1., 1.],
                },
                holes: vec![],
            },
        },
    );
    assert!(
        plan(&separated, &operation(&separated, 0.1, 0.1))
            .unwrap_err()
            .to_string()
            .contains("edge-connected")
    );
    let mut m = grid();
    let owner = *m.faces.keys().next().unwrap();
    m.game_attributes
        .uv1
        .insert(owner, m.faces[&owner].corner_uvs.clone());
    m.game_attributes
        .colors
        .insert(owner, vec![[0.2, 0.3, 0.4, 1.]; 4]);
    let p = plan(&m, &operation(&m, 0.2, 0.3)).unwrap();
    let out = evaluate_reference(&p).unwrap();
    for id in &p.output_roles["wireframe"] {
        assert_eq!(
            out.game_attributes.uv1.contains_key(id),
            p.provenance[id] == vec![owner]
        );
        assert_eq!(
            out.game_attributes.colors.contains_key(id),
            p.provenance[id] == vec![owner]
        );
    }
}

#[test]
fn nearly_collapsed_apertures_reaudit_every_target_at_final_feature_scale() {
    let diamond = obj::import_obj(
        "v 1 0 0\nv 2 1 0\nv 1 2 0\nv 0 1 0\nf 1 2 3 4\n",
        &obj::ImportOptions::default(),
        1,
    )
    .unwrap()
    .mesh;
    assert!(
        plan(&diamond, &operation(&diamond, 0.70705, 0.1))
            .unwrap_err()
            .to_string()
            .contains("dimension-relative")
    );
    for faces in ["f 1 2 5 4\nf 2 3 6 5\n", "f 2 3 6 5\nf 1 2 5 4\n"] {
        let text = format!("v 0 0 0\nv 0.5 0 0\nv 2 0 0\nv 0 2 0\nv 0.5 2 0\nv 2 2 0\n{faces}");
        let source = obj::import_obj(&text, &obj::ImportOptions::default(), 1)
            .unwrap()
            .mesh;
        assert!(
            plan(&source, &operation(&source, 0.33332, 0.1))
                .unwrap_err()
                .to_string()
                .contains("dimension-relative")
        );
    }
}
