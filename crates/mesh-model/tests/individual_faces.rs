use mesh_model::*;
use std::collections::BTreeSet;

fn eval(source: &PolyMesh, operation: Operation) -> PolyMesh {
    evaluate_reference(&plan(source, &operation).unwrap()).unwrap()
}
fn cube() -> PolyMesh {
    eval(
        &PolyMesh::default(),
        Operation::Primitive(Primitive::Box { size: [2.; 3] }),
    )
}
fn profile(points: Vec<[f32; 2]>, holes: Vec<ProfileHole>) -> PolyMesh {
    eval(
        &PolyMesh::default(),
        Operation::Primitive(Primitive::Profile {
            profile: Profile {
                outer: ProfileShape::Polygon { points },
                holes,
            },
        }),
    )
}
fn measure(source: &PolyMesh, faces: &[FaceId], volume: bool) -> f64 {
    faces
        .iter()
        .map(|id| {
            let face = &source.faces[id];
            face_triangles(source, face)
                .unwrap()
                .iter()
                .map(|t| {
                    let [a, b, c] = t.map(|i| source.vertices[&face.vertices[i]].map(f64::from));
                    if volume {
                        (a[0] * (b[1] * c[2] - b[2] * c[1])
                            + a[1] * (b[2] * c[0] - b[0] * c[2])
                            + a[2] * (b[0] * c[1] - b[1] * c[0]))
                            / 6.
                    } else {
                        let u: [f64; 3] = std::array::from_fn(|k| b[k] - a[k]);
                        let v: [f64; 3] = std::array::from_fn(|k| c[k] - a[k]);
                        let n = [
                            u[1] * v[2] - u[2] * v[1],
                            u[2] * v[0] - u[0] * v[2],
                            u[0] * v[1] - u[1] * v[0],
                        ];
                        n.iter().map(|v| v * v).sum::<f64>().sqrt() / 2.
                    }
                })
                .sum::<f64>()
        })
        .sum()
}
fn volume(m: &PolyMesh) -> f64 {
    measure(m, &m.faces.keys().copied().collect::<Vec<_>>(), true)
}
fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 2e-5, "{a} != {b}");
}
fn author(m: &mut PolyMesh) {
    for (&id, f) in &m.faces {
        m.game_attributes.uv1.insert(
            id,
            f.corner_uvs.iter().map(|p| p.map(|x| x * 0.5)).collect(),
        );
        m.game_attributes.colors.insert(
            id,
            f.corner_uvs
                .iter()
                .map(|uv| [uv[0], uv[1], 0.75, 1.])
                .collect(),
        );
    }
    for edge in m.edges.values_mut() {
        edge.crease = 0.375;
    }
}
#[test]
fn inset_square_preserves_surface_volume_and_independent_caps_with_attributes() {
    let mut m = cube();
    author(&mut m);
    let top = select_normal(&m, [0., 0., 1.], 0.999).unwrap()[0];
    let p = plan(
        &m,
        &Operation::InsetFacesIndividual {
            faces: vec![top],
            distance: 0.25,
        },
    )
    .unwrap();
    let out = evaluate_reference(&p).unwrap();
    let cap = p.output_roles["cap"][0];
    close(measure(&out, &[cap], false), 2.25);
    close(measure(&out, &p.output_roles["rim"], false), 1.75);
    close(volume(&out), 8.);
    assert_eq!(p.output_roles["source_0.cap"], vec![cap]);
    assert_eq!(p.provenance[&cap], vec![top]);
    let expected = m.faces[&top]
        .corner_uvs
        .iter()
        .map(|uv| uv.map(|v| v * 0.75 + 0.125))
        .collect::<Vec<_>>();
    assert_eq!(out.faces[&cap].corner_uvs, expected);
    assert_eq!(
        out.game_attributes.uv1[&cap],
        expected
            .iter()
            .map(|uv| uv.map(|v| v * 0.5))
            .collect::<Vec<_>>()
    );
    assert_eq!(
        out.game_attributes.colors[&cap],
        expected
            .iter()
            .map(|uv| [uv[0], uv[1], 0.75, 1.])
            .collect::<Vec<_>>()
    );
    for &side in &p.output_roles["rim"] {
        assert_eq!(p.provenance[&side], vec![top]);
        assert_eq!(
            out.faces[&side].corner_uvs,
            vec![[0., 0.], [1., 0.], [1., 1.], [0., 1.]]
        );
        assert_eq!(out.game_attributes.uv1[&side], out.faces[&side].corner_uvs);
    }
    for (&id, f) in &m.faces {
        if id != top {
            assert_eq!(f, &out.faces[&id]);
        }
    }
    for id in &p.edge_roles["root"] {
        assert_eq!(out.edges[id].crease, 0.375);
        assert!(out.edges[id].seam);
    }
    for id in &p.edge_roles["top"] {
        assert_eq!(out.edges[id].crease, 0.375);
        assert!(out.edges[id].seam);
    }
}
#[test]
fn signed_individual_extrusion_has_analytic_frustum_volume_and_normal_direction() {
    let m = cube();
    for (normal, height, scale) in [
        ([0., 0., 1.], 1., 0.5),
        ([0., 0., 1.], -0.5, 0.5),
        ([0., 0., -1.], 1., 1.25),
    ] {
        let face = select_normal(&m, normal, 0.999).unwrap()[0];
        let p = plan(
            &m,
            &Operation::ExtrudeFacesIndividual {
                faces: vec![face],
                distance: height,
                scale,
            },
        )
        .unwrap();
        let out = evaluate_reference(&p).unwrap();
        close(
            volume(&out),
            8. + 4. * f64::from(height) * (1. + f64::from(scale) + f64::from(scale * scale)) / 3.,
        );
        close(
            measure(&out, &p.output_roles["cap"], false),
            4. * f64::from(scale * scale),
        );
        assert_eq!(p.output_roles["cap"], vec![face]);
        for vertex in &out.faces[&face].vertices {
            close(
                f64::from(out.vertices[vertex][2]),
                normal[2] * (1. + f64::from(height)),
            );
        }
    }
}
#[test]
fn extrusion_scaling_uses_area_centroid_for_asymmetric_polygon() {
    let m = profile(vec![[0., 0.], [4., 0.], [2., 2.], [0., 2.]], vec![]);
    let face = *m.faces.keys().next().unwrap();
    let out = eval(
        &m,
        Operation::ExtrudeFacesIndividual {
            faces: vec![face],
            distance: 1.,
            scale: 0.5,
        },
    );
    for (old, new) in m.faces[&face]
        .vertices
        .iter()
        .zip(&out.faces[&face].vertices)
    {
        close(
            f64::from(out.vertices[new][0]),
            f64::from(m.vertices[old][0]) * 0.5 + 7. / 9.,
        );
        close(
            f64::from(out.vertices[new][1]),
            f64::from(m.vertices[old][1]) * 0.5 + 4. / 9.,
        );
    }
}
#[test]
fn adjacent_coplanar_inset_then_extrusion_has_separate_caps_and_exact_volume() {
    let m = cube();
    let top = select_normal(&m, [0., 0., 1.], 0.999).unwrap();
    let m = eval(
        &m,
        Operation::SubdivideFaces {
            faces: top,
            segments: 2,
        },
    );
    let faces = select_normal(&m, [0., 0., 1.], 0.999).unwrap();
    assert_eq!(faces.len(), 4);
    assert!(
        plan(
            &m,
            &Operation::ExtrudeFacesIndividual {
                faces: faces.clone(),
                distance: 0.5,
                scale: 1.
            }
        )
        .is_err()
    );
    let p = plan(
        &m,
        &Operation::InsetFacesIndividual {
            faces,
            distance: 0.125,
        },
    )
    .unwrap();
    let inset = evaluate_reference(&p).unwrap();
    let p = plan(
        &inset,
        &Operation::ExtrudeFacesIndividual {
            faces: p.output_roles["cap"].clone(),
            distance: 0.5,
            scale: 1.,
        },
    )
    .unwrap();
    let out = evaluate_reference(&p).unwrap();
    assert_eq!(p.output_roles["cap"].len(), 4);
    close(volume(&out), 8. + 4. * 0.75 * 0.75 * 0.5);
    let mut seen = BTreeSet::new();
    for id in &p.output_roles["cap"] {
        for v in &out.faces[id].vertices {
            assert!(seen.insert(v));
        }
    }
}
#[test]
fn noncoplanar_adjacent_faces_move_along_their_own_normals() {
    let m = cube();
    let mut faces = select_normal(&m, [0., 0., 1.], 0.999).unwrap();
    faces.extend(select_normal(&m, [1., 0., 0.], 0.999).unwrap());
    let p = plan(
        &m,
        &Operation::InsetFacesIndividual {
            faces,
            distance: 0.25,
        },
    )
    .unwrap();
    let inset = evaluate_reference(&p).unwrap();
    let p = plan(
        &inset,
        &Operation::ExtrudeFacesIndividual {
            faces: p.output_roles["cap"].clone(),
            distance: 0.5,
            scale: 1.,
        },
    )
    .unwrap();
    let out = evaluate_reference(&p).unwrap();
    close(volume(&out), 8. + 2. * 2.25 * 0.5);
    for id in &p.output_roles["cap"] {
        assert!(
            out.faces[id]
                .vertices
                .iter()
                .all(|v| out.vertices[v][0] == 1.5)
                || out.faces[id]
                    .vertices
                    .iter()
                    .all(|v| out.vertices[v][2] == 1.5)
        );
    }
}
#[test]
fn concave_inset_remains_mitered_and_concave_extrusion_scales_about_area_centroid() {
    let m = profile(
        vec![[0., 0.], [6., 0.], [6., 2.], [2., 2.], [2., 6.], [0., 6.]],
        vec![],
    );
    let face = *m.faces.keys().next().unwrap();
    let p = plan(
        &m,
        &Operation::InsetFacesIndividual {
            faces: vec![face],
            distance: 0.25,
        },
    )
    .unwrap();
    let out = evaluate_reference(&p).unwrap();
    close(measure(&out, &p.output_roles["cap"], false), 14.25);
    close(measure(&out, &p.output_roles["rim"], false), 5.75);
    let p = plan(
        &m,
        &Operation::ExtrudeFacesIndividual {
            faces: vec![face],
            distance: 1.,
            scale: 0.8,
        },
    )
    .unwrap();
    close(
        measure(
            &evaluate_reference(&p).unwrap(),
            &p.output_roles["cap"],
            false,
        ),
        12.8,
    );
}
#[test]
fn invalid_inputs_holes_and_collisions_fail_without_source_mutation() {
    let m = cube();
    let face = select_normal(&m, [0., 0., 1.], 0.999).unwrap()[0];
    let before = m.clone();
    for op in [
        Operation::InsetFacesIndividual {
            faces: vec![face],
            distance: 1.,
        },
        Operation::InsetFacesIndividual {
            faces: vec![face],
            distance: 0.,
        },
        Operation::InsetFacesIndividual {
            faces: vec![face, face],
            distance: 0.1,
        },
        Operation::ExtrudeFacesIndividual {
            faces: vec![face],
            distance: -3.,
            scale: 1.,
        },
        Operation::ExtrudeFacesIndividual {
            faces: vec![face],
            distance: 1.,
            scale: 0.,
        },
        Operation::ExtrudeFacesIndividual {
            faces: vec![face],
            distance: f32::NAN,
            scale: 1.,
        },
    ] {
        assert!(plan(&m, &op).is_err());
        assert_eq!(m, before);
    }
    let ring = profile(
        vec![[-2., -2.], [2., -2.], [2., 2.], [-2., 2.]],
        vec![ProfileHole {
            name: "hole".into(),
            shape: ProfileShape::Rectangle {
                center: [0., 0.],
                size: [1., 1.],
            },
        }],
    );
    for op in [
        Operation::InsetFacesIndividual {
            faces: ring.faces.keys().copied().collect(),
            distance: 0.1,
        },
        Operation::ExtrudeFacesIndividual {
            faces: ring.faces.keys().copied().collect(),
            distance: 1.,
            scale: 1.,
        },
    ] {
        assert!(
            plan(&ring, &op)
                .unwrap_err()
                .to_string()
                .contains("no holes")
        );
    }
}
#[test]
fn mixed_channel_presence_on_independent_faces_is_preserved_per_owner() {
    let mut m = cube();
    let top = select_normal(&m, [0., 0., 1.], 0.999).unwrap()[0];
    m.game_attributes
        .uv1
        .insert(top, m.faces[&top].corner_uvs.clone());
    let faces = m.faces.keys().copied().collect::<Vec<_>>();
    let p = plan(
        &m,
        &Operation::InsetFacesIndividual {
            faces,
            distance: 0.2,
        },
    )
    .unwrap();
    let out = evaluate_reference(&p).unwrap();
    for (&id, ancestors) in &p.provenance {
        if ancestors == &vec![top] {
            assert!(out.game_attributes.uv1.contains_key(&id));
        } else if out.faces.contains_key(&id) {
            assert!(!out.game_attributes.uv1.contains_key(&id));
        }
    }
}

#[test]
fn individual_source_and_generated_budgets_precede_geometric_validation() {
    let mut source = PolyMesh::default();
    for i in 0..300 {
        source.faces.insert(
            FaceId(i + 1),
            PolyFace {
                quad_diagonal: None,
                shading: Default::default(),
                vertices: (0..64).map(VertexId).collect(),
                corner_uvs: vec![[0.; 2]; 64],
                material: 0,
                hole_starts: vec![],
                hole_names: vec![],
            },
        );
    }
    for inset in [false, true] {
        let op = if inset {
            Operation::InsetFacesIndividual {
                faces: vec![FaceId(1)],
                distance: 0.1,
            }
        } else {
            Operation::ExtrudeFacesIndividual {
                faces: vec![FaceId(1)],
                distance: 0.1,
                scale: 1.,
            }
        };
        assert!(
            plan(&source, &op)
                .unwrap_err()
                .to_string()
                .contains("16384 triangles")
        );
        let op = if inset {
            Operation::InsetFacesIndividual {
                faces: source.faces.keys().copied().collect(),
                distance: 0.1,
            }
        } else {
            Operation::ExtrudeFacesIndividual {
                faces: source.faces.keys().copied().collect(),
                distance: 0.1,
                scale: 1.,
            }
        };
        assert!(
            plan(&source, &op)
                .unwrap_err()
                .to_string()
                .contains("16384 generated faces")
        );
    }
}
#[test]
fn tiny_features_at_large_coordinates_fail_the_relative_placement_bound() {
    let source = cube();
    let vertices = source.vertices.keys().copied().collect();
    let moved = eval(
        &source,
        Operation::Transform {
            vertices,
            matrix: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
            offset: [1_000_000., 0., 0.],
        },
    );
    let faces = select_normal(&moved, [0., 0., 1.], 0.999).unwrap();
    for op in [
        Operation::InsetFacesIndividual {
            faces: faces.clone(),
            distance: 0.01,
        },
        Operation::ExtrudeFacesIndividual {
            faces,
            distance: 0.01,
            scale: 0.999,
        },
    ] {
        assert!(
            plan(&moved, &op)
                .unwrap_err()
                .to_string()
                .contains("dimension-relative")
        );
    }
}
