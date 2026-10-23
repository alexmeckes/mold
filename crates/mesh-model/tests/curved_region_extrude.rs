use mesh_model::*;
use std::collections::BTreeSet;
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
fn params() -> curved_region_extrude::Params {
    curved_region_extrude::Params {
        direction: [0., 0., 1.],
        offset: [0., 0., 0.8],
        scale: [0.8, 0.7],
        twist_degrees: 15.,
        segments: 3,
        pivot: [2., 2., 0.],
        tangent: [1., 0., 0.],
    }
}
#[test]
fn nonplanar_quad_disk_retains_cap_connectivity_attributes_and_exact_authored_transform() {
    let m = fixture();
    let faces = selected(&m);
    assert_eq!(faces.len(), 4);
    let p = params();
    let plan = plan(
        &m,
        &Operation::ExtrudeCurvedRegion {
            faces: faces.clone(),
            params: p.clone(),
        },
    )
    .unwrap();
    let out = evaluate_reference(&plan).unwrap();
    assert_eq!(plan.output_roles["cap"], faces);
    assert_eq!(plan.output_roles["sides"].len(), 24);
    assert_eq!(out.faces.len(), 40);
    let mut top = BTreeSet::new();
    for id in &faces {
        let a = &m.faces[id];
        let b = &out.faces[id];
        assert_eq!(a.corner_uvs, b.corner_uvs);
        assert_eq!(a.material, b.material);
        assert_eq!(a.shading, b.shading);
        assert_eq!(m.game_attributes.uv1[id], out.game_attributes.uv1[id]);
        assert_eq!(m.game_attributes.colors[id], out.game_attributes.colors[id]);
        for (old, new) in a.vertices.iter().zip(&b.vertices) {
            let q = m.vertices[old];
            let (s, c) = 15f64.to_radians().sin_cos();
            let u = f64::from(q[0] - 2.) * 0.8;
            let v = f64::from(q[1] - 2.) * 0.7;
            let want = [
                2. + u * c - v * s,
                2. + u * s + v * c,
                f64::from(q[2]) + 0.8,
            ];
            for (k, w) in want.iter().enumerate() {
                assert!((f64::from(out.vertices[new][k]) - w).abs() < 3e-7);
            }
            top.insert(*new);
        }
    }
    assert_eq!(top.len(), 9);
    assert_eq!(plan.vertex_roles["top"].len(), 9);
    assert_eq!(plan.edge_roles["root"].len(), 8);
    assert_eq!(plan.edge_roles["top"].len(), 8);
    spatial::reject_intersections(&out).unwrap();
    for id in m.faces.keys().filter(|id| !faces.contains(id)) {
        assert_eq!(m.faces[id], out.faces[id]);
    }
}
#[test]
fn rejects_disconnected_holes_bad_frame_degenerate_and_precision_inputs() {
    let m = fixture();
    let f = selected(&m);
    for p in [
        curved_region_extrude::Params {
            pivot: [1e20, 0., 0.],
            ..params()
        },
        curved_region_extrude::Params {
            pivot: [1e20, 0., 0.],
            scale: [1., 1.],
            twist_degrees: 0.,
            ..params()
        },
        curved_region_extrude::Params {
            direction: [0.; 3],
            ..params()
        },
        curved_region_extrude::Params {
            tangent: [0., 0., 1.],
            ..params()
        },
        curved_region_extrude::Params {
            offset: [1., 0., 0.],
            ..params()
        },
        curved_region_extrude::Params {
            scale: [0., 1.],
            ..params()
        },
        curved_region_extrude::Params {
            segments: 0,
            ..params()
        },
        curved_region_extrude::Params {
            offset: [0., 0., 1e-20],
            ..params()
        },
        curved_region_extrude::Params {
            direction: [0., 0., -1.],
            ..params()
        },
    ] {
        assert!(
            plan(
                &m,
                &Operation::ExtrudeCurvedRegion {
                    faces: f.clone(),
                    params: p
                }
            )
            .is_err()
        );
    }
    let ids = m.faces.keys().copied().collect::<Vec<_>>();
    for faces in [
        vec![ids[0], ids[15]],
        ids.iter().copied().filter(|id| *id != ids[5]).collect(),
        vec![ids[0], ids[0]],
    ] {
        assert!(
            plan(
                &m,
                &Operation::ExtrudeCurvedRegion {
                    faces,
                    params: params()
                }
            )
            .is_err()
        );
    }
}

#[test]
fn tiny_interior_edge_controls_precision_even_with_large_boundary() {
    let mut m = fixture();
    let center = *m
        .vertices
        .iter()
        .find(|(_, p)| **p == [2., 2., 0.])
        .unwrap()
        .0;
    m.vertices.insert(center, [1. + 1e-6, 2., 0.04]);
    for f in m.faces.values_mut() {
        f.quad_diagonal = Some(QuadDiagonal::ZeroTwo);
    }
    validate(&m).unwrap();
    let faces = selected(&m);
    let result = plan(
        &m,
        &Operation::ExtrudeCurvedRegion {
            faces,
            params: curved_region_extrude::Params {
                scale: [0.001, 0.001],
                twist_degrees: 0.,
                ..params()
            },
        },
    );
    assert!(
        result
            .unwrap_err()
            .to_string()
            .contains("conditioning bound")
    );
}

#[test]
fn nonplanar_closed_head_supports_nose_and_both_ears_with_projected_volume_expectation() {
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
    let mut m = evaluate_reference(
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
    let initial_faces = m.faces.len();
    for direction in [[0., 1., 0.], [1., 0., 0.], [-1., 0., 0.]] {
        let axial = direction.iter().position(|v| *v != 0.).unwrap();
        // A normal alone also matches new nose sidewalls when selecting an ear.
        // Keep the intended outer sphere region spatially bounded at this step.
        let ids = select_normal(&m, direction, 0.9)
            .unwrap()
            .into_iter()
            .filter(|id| {
                m.faces[id]
                    .vertices
                    .iter()
                    .all(|v| f64::from(m.vertices[v][axial]) * direction[axial] > 0.8)
            })
            .collect::<Vec<_>>();
        assert_eq!(ids.len(), 4);
        let i = (axial + 1) % 3;
        let j = (axial + 2) % 3;
        let projected_area: f64 = ids
            .iter()
            .map(|id| {
                let f = &m.faces[id];
                (0..4)
                    .map(|k| {
                        let a = m.vertices[&f.vertices[k]];
                        let b = m.vertices[&f.vertices[(k + 1) % 4]];
                        f64::from(a[i]) * f64::from(b[j]) - f64::from(a[j]) * f64::from(b[i])
                    })
                    .sum::<f64>()
                    .abs()
                    / 2.
            })
            .sum();
        let before = volume(&m);
        let p = curved_region_extrude::Params {
            direction: direction.map(|v| v as f32),
            tangent: [0., 0., 1.],
            pivot: [0.; 3],
            offset: direction.map(|x| (x * 0.25) as f32),
            scale: [1.; 2],
            twist_degrees: 0.,
            segments: 2,
        };
        let op = plan(
            &m,
            &Operation::ExtrudeCurvedRegion {
                faces: ids,
                params: p,
            },
        )
        .unwrap();
        m = evaluate_reference(&op).unwrap();
        assert!((volume(&m) - before - projected_area * 0.25).abs() < 1e-6);
    }
    assert_eq!(m.faces.len(), initial_faces + 48);
    validate(&m).unwrap();
}
