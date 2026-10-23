use mesh_model::*;
fn fixture() -> PolyMesh {
    let mut text = String::new();
    for y in 0..5 {
        for x in 0..5 {
            text.push_str(&format!("v {x} {y} {}\n", 0.04 * (x as f32 - 2.).powi(2)));
        }
    }
    for y in 0..4 {
        for x in 0..4 {
            let a = y * 5 + x + 1;
            text.push_str(&format!("f {a} {} {} {}\n", a + 1, a + 6, a + 5));
        }
    }
    let mut m = obj::import_obj(&text, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh;
    for (&id, f) in &mut m.faces {
        f.material = id.0 as u32;
        f.shading = FaceShading::Smooth;
        m.game_attributes.uv1.insert(id, f.corner_uvs.clone());
        m.game_attributes
            .colors
            .insert(id, vec![[0.2, 0.4, 0.6, 1.]; 4]);
    }
    m
}
fn selected(m: &PolyMesh) -> Vec<FaceId> {
    m.faces
        .iter()
        .filter(|(_, f)| {
            f.vertices.iter().all(|v| {
                let p = m.vertices[v];
                (1. ..=3.).contains(&p[0]) && (1. ..=3.).contains(&p[1])
            })
        })
        .map(|(&id, _)| id)
        .collect()
}

fn params() -> extrude_normal_region::Params {
    extrude_normal_region::Params {
        distance: 0.15,
        taper: 0.8,
        segments: 3,
    }
}
#[test]
fn frozen_area_normals_taper_and_cap_fields_match_independent_parabolic_patch() {
    for distance in [-0.15, 0.15] {
        let mut m = fixture();
        for edge in m.edges.values_mut() {
            edge.crease = 0.7;
            edge.seam = true;
        }
        let faces = selected(&m);
        let p = extrude_normal_region::Params {
            distance,
            ..params()
        };
        let op = plan(
            &m,
            &Operation::ExtrudeNormalRegion {
                faces: faces.clone(),
                params: p.clone(),
            },
        )
        .unwrap();
        let out = evaluate_reference(&op).unwrap();
        assert_eq!(op.output_roles["cap"], faces);
        assert_eq!(op.output_roles["sides"].len(), 24);
        assert_eq!(op.vertex_roles["top"].len(), 9);
        assert_eq!(op.edge_roles["top"].len(), 8);
        assert_eq!(op.edge_roles["root"].len(), 8);
        let mut mapping = std::collections::BTreeMap::new();
        for id in &faces {
            let old = &m.faces[id];
            let new = &out.faces[id];
            assert_eq!(old.corner_uvs, new.corner_uvs);
            assert_eq!(old.material, new.material);
            assert_eq!(old.shading, new.shading);
            assert_eq!(m.game_attributes.uv1[id], out.game_attributes.uv1[id]);
            assert_eq!(m.game_attributes.colors[id], out.game_attributes.colors[id]);
            for (&a, &b) in old.vertices.iter().zip(&new.vertices) {
                mapping.insert(a, b);
                let q = m.vertices[&a].map(f64::from);
                // Source is z=.04*(x-2)^2. Its two strips have slopes -/+ .04.
                // Equal-area contributions cancel exactly on the middle column.
                let nx = if q[0] == 1. {
                    0.04f64
                } else if q[0] == 3. {
                    -0.04
                } else {
                    0.
                };
                let length = (1. + nx * nx).sqrt();
                let n = [nx / length, 0., 1. / length];
                let centroid = [2., 2., 0.08 / 3.];
                for k in 0..3 {
                    let want = centroid[k]
                        + f64::from(p.taper) * (q[k] - centroid[k])
                        + f64::from(distance) * n[k];
                    assert!((f64::from(out.vertices[&b][k]) - want).abs() < 2e-7);
                }
            }
        }
        for edge in m.edges.values() {
            if let (Some(&a), Some(&b)) = (
                mapping.get(&edge.vertices[0]),
                mapping.get(&edge.vertices[1]),
            ) {
                let mapped = out
                    .edges
                    .values()
                    .find(|e| e.vertices.contains(&a) && e.vertices.contains(&b))
                    .unwrap();
                assert_eq!(mapped.crease, edge.crease);
                assert!(mapped.seam);
            }
        }
        for id in m.faces.keys().filter(|id| !faces.contains(id)) {
            assert_eq!(m.faces[id], out.faces[id]);
        }
        validate(&out).unwrap();
    }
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
#[test]
fn signed_planar_recess_and_taper_have_independent_frustum_volume() {
    let source = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box { size: [2.; 3] }),
        )
        .unwrap(),
    )
    .unwrap();
    let faces = select_normal(&source, [0., 0., 1.], 0.999).unwrap();
    for distance in [-0.25, 0.25] {
        let taper = 0.6;
        let p = extrude_normal_region::Params {
            distance,
            taper,
            segments: 4,
        };
        let out = evaluate_reference(
            &plan(
                &source,
                &Operation::ExtrudeNormalRegion {
                    faces: faces.clone(),
                    params: p,
                },
            )
            .unwrap(),
        )
        .unwrap();
        let expected =
            8. + 4. * f64::from(distance) / 3. * (1. + f64::from(taper) + f64::from(taper).powi(2));
        assert!((volume(&out) - expected).abs() < 1e-6);
        assert!(out.edges.values().all(|e| {
            out.faces
                .values()
                .filter(|f| {
                    f.vertices.contains(&e.vertices[0]) && f.vertices.contains(&e.vertices[1])
                })
                .count()
                == 2
        }));
        validate(&out).unwrap();
    }
}
#[test]
fn curved_head_supports_small_inward_and_outward_offsets_and_rejects_collision() {
    let source = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Sphere {
                radius: 1.,
                segments: 16,
                rings: 8,
            }),
        )
        .unwrap(),
    )
    .unwrap();
    let faces = select_normal(&source, [0., 1., 0.], 0.9).unwrap();
    assert_eq!(faces.len(), 4);
    for distance in [-0.12, -0.02, 0.02, 0.12] {
        let out = evaluate_reference(
            &plan(
                &source,
                &Operation::ExtrudeNormalRegion {
                    faces: faces.clone(),
                    params: extrude_normal_region::Params {
                        distance,
                        taper: 1.,
                        segments: 2,
                    },
                },
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(out.faces.len(), source.faces.len() + 16);
        assert_eq!(volume(&out) > volume(&source), distance > 0.);
        validate(&out).unwrap();
    }
    assert!(
        plan(
            &source,
            &Operation::ExtrudeNormalRegion {
                faces,
                params: extrude_normal_region::Params {
                    distance: -2.5,
                    taper: 1.,
                    segments: 2
                }
            }
        )
        .is_err()
    );
}
#[test]
fn bounded_inputs_and_non_disk_regions_reject() {
    let source = fixture();
    let faces = selected(&source);
    for params in [
        extrude_normal_region::Params {
            distance: 0.,
            ..params()
        },
        extrude_normal_region::Params {
            distance: f32::NAN,
            ..params()
        },
        extrude_normal_region::Params {
            distance: 1e-20,
            ..params()
        },
        extrude_normal_region::Params {
            taper: 0.,
            ..params()
        },
        extrude_normal_region::Params {
            taper: -1.,
            ..params()
        },
        extrude_normal_region::Params {
            segments: 0,
            ..params()
        },
        extrude_normal_region::Params {
            segments: 65,
            ..params()
        },
    ] {
        assert!(
            plan(
                &source,
                &Operation::ExtrudeNormalRegion {
                    faces: faces.clone(),
                    params
                }
            )
            .is_err()
        );
    }
    let ids = source.faces.keys().copied().collect::<Vec<_>>();
    for faces in [
        vec![ids[0], ids[15]],
        ids.iter().copied().filter(|id| *id != ids[5]).collect(),
        vec![ids[0], ids[0]],
    ] {
        assert!(
            plan(
                &source,
                &Operation::ExtrudeNormalRegion {
                    faces,
                    params: params()
                }
            )
            .is_err()
        );
    }
    let mut shifted = source.clone();
    for point in shifted.vertices.values_mut() {
        point[0] += 1e4;
    }
    assert!(
        plan(
            &shifted,
            &Operation::ExtrudeNormalRegion {
                faces: selected(&source),
                params: extrude_normal_region::Params {
                    distance: 1e-4,
                    ..params()
                }
            }
        )
        .is_err()
    );
}

#[test]
fn unequal_face_areas_weight_shared_normal_by_vector_area() {
    let mut source = fixture();
    let faces = selected(&source);
    let center = *source
        .vertices
        .iter()
        .find(|(_, p)| **p == [2., 2., 0.])
        .unwrap()
        .0;
    for point in source.vertices.values_mut() {
        if point[0] == 3. {
            point[0] = 4.;
            point[2] = 0.8;
        } else if point[0] == 4. {
            point[0] = 5.;
            point[2] = 1.2;
        }
    }
    validate(&source).unwrap();
    let op = plan(
        &source,
        &Operation::ExtrudeNormalRegion {
            faces: faces.clone(),
            params: extrude_normal_region::Params {
                distance: 0.15,
                taper: 1.,
                segments: 2,
            },
        },
    )
    .unwrap();
    let out = evaluate_reference(&op).unwrap();
    let id = faces
        .iter()
        .find(|id| source.faces[id].vertices.contains(&center))
        .unwrap();
    let corner = source.faces[id]
        .vertices
        .iter()
        .position(|v| *v == center)
        .unwrap();
    let q = out.vertices[&out.faces[id].vertices[corner]];
    // The left column is width 1 with dz=-.04; right is width 2 with
    // dz=.8. The shared sum is proportional to [(.04-.8),0,(1+2)].
    let nx = -0.76f64 / 3.;
    let length = (1. + nx * nx).sqrt();
    assert!((f64::from(q[0]) - (2. + 0.15 * nx / length)).abs() < 2e-7);
    assert!((f64::from(q[2]) - 0.15 / length).abs() < 2e-7);
}
