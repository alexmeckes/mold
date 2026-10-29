use mesh_model::{
    deform::Deformation,
    profile::{Profile, ProfileShape},
    *,
};
fn apply(m: &PolyMesh, o: Operation) -> PolyMesh {
    evaluate_reference(&plan(m, &o).unwrap()).unwrap()
}
fn profile(shape: ProfileShape) -> PolyMesh {
    apply(
        &PolyMesh::default(),
        Operation::Primitive(Primitive::Profile {
            profile: Profile {
                outer: shape,
                holes: vec![],
            },
        }),
    )
}
fn rectangle() -> PolyMesh {
    profile(ProfileShape::Rectangle {
        center: [0.; 2],
        size: [10., 6.],
    })
}
fn volume(m: &PolyMesh) -> f64 {
    let t = triangulate(m).unwrap();
    t.mesh
        .triangles
        .iter()
        .map(|f| {
            let [a, b, c] = f.map(|i| t.mesh.positions[i as usize].map(f64::from));
            (a[0] * (b[1] * c[2] - b[2] * c[1])
                + a[1] * (b[2] * c[0] - b[0] * c[2])
                + a[2] * (b[0] * c[1] - b[1] * c[0]))
                / 6.
        })
        .sum()
}
fn closed(m: &PolyMesh, euler: isize) {
    let mut incidence = std::collections::BTreeMap::new();
    for f in m.faces.values() {
        for (i, j) in f.boundary_corner_pairs().unwrap() {
            let mut e = [f.vertices[i], f.vertices[j]];
            e.sort();
            *incidence.entry(e).or_insert(0) += 1;
        }
    }
    assert!(incidence.values().all(|n| *n == 2));
    let f = m
        .faces
        .values()
        .map(|f| 1 - f.hole_starts.len() as isize)
        .sum::<isize>();
    assert_eq!(
        m.vertices.len() as isize - m.edges.len() as isize + f,
        euler
    );
}
#[test]
fn rounded_slot_and_regular_profiles_have_independent_bounds_and_areas() {
    let m = profile(ProfileShape::RoundedRectangle {
        center: [0.; 2],
        size: [10., 6.],
        radius: 1.,
        segments: 4,
    });
    let f = *m.faces.keys().next().unwrap();
    assert_eq!(m.vertices.len(), 20);
    let solid = apply(
        &m,
        Operation::ExtrudeProfile {
            face: f,
            height: 2.,
        },
    );
    let area = 60. - 4. + 8. * (std::f64::consts::PI / 8.).sin();
    assert!((volume(&solid) - 2. * area).abs() < 1e-5);
    closed(&solid, 2);
    let m = profile(ProfileShape::Slot {
        center: [0.; 2],
        length: 6.,
        width: 2.,
        segments: 8,
    });
    let f = *m.faces.keys().next().unwrap();
    let solid = apply(
        &m,
        Operation::ExtrudeProfile {
            face: f,
            height: 1.,
        },
    );
    assert!((volume(&solid) - (8. + 8. * (std::f64::consts::PI / 8.).sin())).abs() < 1e-5);
    let m = profile(ProfileShape::RegularPolygon {
        center: [1., 2.],
        radius: 2.,
        sides: 6,
        rotation_degrees: 30.,
    });
    let f = *m.faces.keys().next().unwrap();
    let solid = apply(
        &m,
        Operation::ExtrudeProfile {
            face: f,
            height: 1.,
        },
    );
    assert!((volume(&solid) - 6. * 3f64.sqrt()).abs() < 1e-5);
    assert!(
        plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Profile {
                profile: Profile {
                    outer: ProfileShape::Slot {
                        center: [0.; 2],
                        length: 1.,
                        width: 2.,
                        segments: 8
                    },
                    holes: vec![]
                }
            })
        )
        .is_err()
    );
}
#[test]
fn profile_offsets_and_hollow_extrusion_preserve_exact_rectangular_dimensions() {
    let m = rectangle();
    let face = *m.faces.keys().next().unwrap();
    let q = apply(
        &m,
        Operation::ProfileOffset {
            face,
            distance: -0.5,
        },
    );
    assert_eq!(q.faces, m.faces);
    assert!(
        q.vertices
            .values()
            .all(|v| v[0].abs() == 4.5 && v[1].abs() == 2.5)
    );
    for (floor, expected, euler) in [(1., 105., 2), (0., 60., 0)] {
        let p = plan(
            &m,
            &Operation::HollowExtrude {
                face,
                height: 4.,
                wall: 0.5,
                floor,
            },
        )
        .unwrap();
        let q = evaluate_reference(&p).unwrap();
        closed(&q, euler);
        assert!((volume(&q) - expected).abs() < 1e-8);
        assert_eq!(p.output_roles["inner_walls"].len(), 4);
        assert_eq!(p.output_roles["rim"].len(), 1);
    }
    for wall in [3., 4., f32::NAN] {
        assert!(
            plan(
                &m,
                &Operation::HollowExtrude {
                    face,
                    height: 4.,
                    wall,
                    floor: 1.
                }
            )
            .is_err()
        );
    }
}
#[test]
fn closed_square_sweep_shares_seam_and_has_analytic_volume() {
    let m = profile(ProfileShape::Rectangle {
        center: [0.; 2],
        size: [0.5; 2],
    });
    let face = *m.faces.keys().next().unwrap();
    let op = Operation::ClosedSweep {
        face,
        path: vec![[-2., -2., 0.], [2., -2., 0.], [2., 2., 0.], [-2., 2., 0.]],
        initial_up: [0., 0., 1.],
        twist_degrees: 0.,
    };
    let p = plan(&m, &op).unwrap();
    assert!(!p.output_roles.contains_key("start_cap"));
    let q = evaluate_reference(&p).unwrap();
    closed(&q, 0);
    assert_eq!(q.vertices.len(), 16);
    assert!((volume(&q) - 2. * 2f64.sqrt()).abs() < 1e-5);
    assert!(q.edges.values().any(|e| e.seam));
}
#[test]
fn closed_nonplanar_sweep_corrects_holonomy_and_rejects_fractional_turn() {
    let m = profile(ProfileShape::Rectangle {
        center: [0.; 2],
        size: [0.2, 0.3],
    });
    let face = *m.faces.keys().next().unwrap();
    let path = (0..16)
        .map(|i| {
            let a = std::f32::consts::TAU * i as f32 / 16.;
            [3. * a.cos(), 3. * a.sin(), 0.3 * (2. * a).sin()]
        })
        .collect::<Vec<_>>();
    let q = apply(
        &m,
        Operation::ClosedSweep {
            face,
            path: path.clone(),
            initial_up: [0., 0., 1.],
            twist_degrees: 360.,
        },
    );
    closed(&q, 0);
    assert_eq!(q.vertices.len(), 64);
    assert!(volume(&q) > 0.);
    assert!(
        plan(
            &m,
            &Operation::ClosedSweep {
                face,
                path,
                initial_up: [0., 0., 1.],
                twist_degrees: 45.
            }
        )
        .is_err()
    );
}
#[test]
fn chamfer_network_handles_oblique_connected_corners() {
    let mut m = apply(
        &PolyMesh::default(),
        Operation::Primitive(Primitive::Box { size: [2.; 3] }),
    );
    m = apply(
        &m,
        Operation::Transform {
            vertices: m.vertices.keys().copied().collect(),
            matrix: [[1., 0., 0.3], [0., 1., 0.], [0., 0., 1.]],
            offset: [0.; 3],
        },
    );
    let edges = m.edges.keys().copied().collect();
    let p = plan(&m, &Operation::ChamferNetwork { edges, width: 0.2 }).unwrap();
    assert_eq!(p.output_roles["corner_faces"].len(), 8);
    assert_eq!(p.output_roles["bevel_faces"].len(), 12);
    let q = evaluate_reference(&p).unwrap();
    closed(&q, 2);
    assert!(volume(&q) > 6. && volume(&q) < 8.);
    assert!(
        plan(
            &m,
            &Operation::ChamferNetwork {
                edges: m.edges.keys().copied().collect(),
                width: 2.
            }
        )
        .is_err()
    );
}
#[test]
fn deformations_keep_ids_uvs_and_match_independent_targets() {
    let mut m = apply(
        &PolyMesh::default(),
        Operation::Primitive(Primitive::Cylinder {
            radius: 1.,
            height: 2.,
            segments: 8,
        }),
    );
    let faces = m
        .faces
        .iter()
        .filter(|(_, f)| f.vertices.len() == 4)
        .map(|(id, _)| *id)
        .collect();
    m = apply(
        &m,
        Operation::SetQuadDiagonal {
            faces,
            diagonal: Some(QuadDiagonal::ZeroTwo),
        },
    );
    for d in [
        Deformation::Taper {
            origin: [0.; 3],
            length: 2.,
            factor: 0.5,
        },
        Deformation::Twist {
            origin: [0.; 3],
            length: 2.,
            angle_degrees: 30.,
        },
        Deformation::Bend {
            origin: [0.; 3],
            length: 2.,
            angle_degrees: 45.,
        },
    ] {
        let q = apply(
            &m,
            Operation::Deform {
                vertices: m.vertices.keys().copied().collect(),
                deformation: d.clone(),
            },
        );
        assert_eq!(q.faces, m.faces);
        assert_eq!(q.edges, m.edges);
        closed(&q, 2);
        for (id, p) in &m.vertices {
            let [x, y, z] = p.map(f64::from);
            let expected = match d {
                Deformation::Lattice { .. } => {
                    unreachable!("lattice has separate Bernstein fixtures")
                }
                Deformation::Taper { .. } => {
                    let s = 1. - 0.5 * (z / 2. + 0.5);
                    [x * s, y * s, z]
                }
                Deformation::Twist { .. } => {
                    let a = 30f64.to_radians() * z / 2.;
                    [x * a.cos() - y * a.sin(), x * a.sin() + y * a.cos(), z]
                }
                Deformation::Bend { .. } => {
                    let r = 2. / 45f64.to_radians();
                    let a = z / r;
                    [(r + x) * a.cos() - r, y, (r + x) * a.sin()]
                }
            };
            for (a, b) in q.vertices[id].iter().zip(expected) {
                assert!((f64::from(*a) - b).abs() < 1e-6);
            }
        }
        if matches!(d, Deformation::Taper { .. }) {
            assert!((volume(&q) - volume(&m) * 1.75 / 3.).abs() < 1e-5);
        }
    }
    assert!(
        plan(
            &m,
            &Operation::Deform {
                vertices: m.vertices.keys().take(1).copied().collect(),
                deformation: Deformation::Taper {
                    origin: [0.; 3],
                    length: 2.,
                    factor: 0.5
                }
            }
        )
        .is_err()
    );
}
#[test]
fn numerical_ranges_and_unsafe_deformations_reject_without_geometry_repair() {
    let m = profile(ProfileShape::Rectangle {
        center: [1e6, 0.],
        size: [64.; 2],
    });
    let face = *m.faces.keys().next().unwrap();
    assert!(
        plan(
            &m,
            &Operation::ProfileOffset {
                face,
                distance: 0.001
            }
        )
        .is_err()
    );
    let op = Operation::Primitive(Primitive::Profile {
        profile: Profile {
            outer: ProfileShape::RegularPolygon {
                center: [1e6, 0.],
                radius: 1.,
                sides: 8,
                rotation_degrees: 0.,
            },
            holes: vec![],
        },
    });
    assert!(plan(&PolyMesh::default(), &op).is_err());
    let m = apply(
        &PolyMesh::default(),
        Operation::Primitive(Primitive::Box { size: [2.; 3] }),
    );
    for d in [
        Deformation::Taper {
            origin: [0.; 3],
            length: 2.,
            factor: 0.,
        },
        Deformation::Twist {
            origin: [0.; 3],
            length: 2.,
            angle_degrees: 200.,
        },
        Deformation::Bend {
            origin: [0.; 3],
            length: 1.,
            angle_degrees: 180.,
        },
    ] {
        assert!(
            plan(
                &m,
                &Operation::Deform {
                    vertices: m.vertices.keys().copied().collect(),
                    deformation: d
                }
            )
            .is_err()
        );
    }
    let n = apply(
        &m,
        Operation::Transform {
            vertices: m.vertices.keys().copied().collect(),
            matrix: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
            offset: [1e6, 0., 0.],
        },
    );
    assert!(
        plan(
            &n,
            &Operation::ChamferNetwork {
                edges: n.edges.keys().copied().collect(),
                width: 0.1
            }
        )
        .is_err()
    );
}
#[test]
fn closed_sweep_reversed_profile_preserves_surface_and_holed_sections_remain_closed() {
    let m = profile(ProfileShape::Rectangle {
        center: [0.; 2],
        size: [0.5; 2],
    });
    let face = *m.faces.keys().next().unwrap();
    let op = Operation::ClosedSweep {
        face,
        path: vec![[-2., -2., 0.], [2., -2., 0.], [2., 2., 0.], [-2., 2., 0.]],
        initial_up: [0., 0., 1.],
        twist_degrees: 0.,
    };
    let a = apply(&m, op.clone());
    let mut reverse = m.clone();
    let f = reverse.faces.get_mut(&face).unwrap();
    f.vertices.reverse();
    f.corner_uvs.reverse();
    let b = apply(&reverse, op);
    assert!((volume(&a) - volume(&b)).abs() < 1e-8);
    closed(&b, 0);
    let m = apply(
        &PolyMesh::default(),
        Operation::Primitive(Primitive::Profile {
            profile: Profile {
                outer: ProfileShape::Rectangle {
                    center: [0.; 2],
                    size: [0.5; 2],
                },
                holes: vec![mesh_model::profile::ProfileHole {
                    name: "bore".into(),
                    shape: ProfileShape::Rectangle {
                        center: [0.; 2],
                        size: [0.25; 2],
                    },
                }],
            },
        }),
    );
    let face = *m.faces.keys().next().unwrap();
    let p = plan(
        &m,
        &Operation::ClosedSweep {
            face,
            path: vec![[-2., -2., 0.], [2., -2., 0.], [2., 2., 0.], [-2., 2., 0.]],
            initial_up: [0., 0., 1.],
            twist_degrees: 0.,
        },
    )
    .unwrap();
    let q = evaluate_reference(&p).unwrap();
    closed(&q, 0);
    assert!((volume(&q) - 1.5 * 2f64.sqrt()).abs() < 1e-5);
    assert!(!p.output_roles["hole_walls.bore"].is_empty());
}

#[test]
fn partial_oblique_chamfers_preserve_metadata_and_reject_protected_edges() {
    let mut m = apply(
        &PolyMesh::default(),
        Operation::Primitive(Primitive::Box { size: [2.; 3] }),
    );
    m = apply(
        &m,
        Operation::Transform {
            vertices: m.vertices.keys().copied().collect(),
            matrix: [[1., 0., 0.3], [0., 1., 0.], [0., 0., 1.]],
            offset: [0.; 3],
        },
    );
    for f in m.faces.values_mut() {
        f.material = 7;
        f.shading = FaceShading::Smooth;
    }
    let corner = *m.vertices.keys().next().unwrap();
    let incident = m
        .edges
        .iter()
        .filter(|(_, e)| e.vertices.contains(&corner))
        .map(|(id, _)| *id)
        .collect::<Vec<_>>();
    for count in 1..=3 {
        let p = plan(
            &m,
            &Operation::ChamferNetwork {
                edges: incident[..count].to_vec(),
                width: 0.15,
            },
        )
        .unwrap();
        let q = evaluate_reference(&p).unwrap();
        closed(&q, 2);
        assert!(
            q.faces
                .values()
                .all(|f| f.material == 7 && f.shading == FaceShading::Smooth)
        );
        for id in &p.output_roles["modified_faces"] {
            assert_eq!(q.faces[id].vertices.len(), q.faces[id].corner_uvs.len());
        }
    }
    m.edges.get_mut(&incident[0]).unwrap().crease = 1.;
    // The bounded crease policy consumes selected creases at isolated ends
    // and fully selected trivalent corners. The degree-two miter remains
    // protected, whether its incident crease is selected or unselected.
    for count in [1, 3] {
        let p = plan(
            &m,
            &Operation::ChamferNetwork {
                edges: incident[..count].to_vec(),
                width: 0.15,
            },
        )
        .unwrap();
        let q = evaluate_reference(&p).unwrap();
        closed(&q, 2);
        assert!(q.edges.values().all(|e| e.crease == 0.));
        assert!(q.faces.values().all(|f| {
            f.material == 7
                && f.shading == FaceShading::Smooth
                && f.vertices.len() == f.corner_uvs.len()
        }));
    }
    for selected in [&incident[..2], &incident[1..]] {
        let error = plan(
            &m,
            &Operation::ChamferNetwork {
                edges: selected.to_vec(),
                width: 0.15,
            },
        )
        .unwrap_err();
        assert!(
            error
                .to_string()
                .contains("two-edge junction contains protected crease edges")
        );
    }
    let m = rectangle();
    let face = *m.faces.keys().next().unwrap();
    assert_eq!(
        apply(&m, Operation::ProfileOffset { face, distance: 0. }),
        m
    );
    let out = apply(
        &m,
        Operation::ProfileOffset {
            face,
            distance: 0.5,
        },
    );
    assert!(
        out.vertices
            .values()
            .all(|p| p[0].abs() == 5.5 && p[1].abs() == 3.5)
    );
}

#[test]
fn tiny_nonzero_bend_retains_large_radius_displacement() {
    let m = apply(
        &PolyMesh::default(),
        Operation::Primitive(Primitive::Plane { size: [2., 2.] }),
    );
    let m = apply(
        &m,
        Operation::Transform {
            vertices: m.vertices.keys().copied().collect(),
            matrix: [[0., 0., 1.], [1., 0., 0.], [0., 1., 0.]],
            offset: [100_000_000., 0., 0.],
        },
    );
    let angle = 5e-11f32;
    let q = apply(
        &m,
        Operation::Deform {
            vertices: m.vertices.keys().copied().collect(),
            deformation: Deformation::Bend {
                origin: [0.; 3],
                length: 2.,
                angle_degrees: angle,
            },
        },
    );
    for (id, p) in &m.vertices {
        let theta = f64::from(angle).to_radians() * f64::from(p[2]) / 2.;
        let expected_z =
            f64::from(p[0]) * theta.sin() + theta.sin() / (f64::from(angle).to_radians() / 2.);
        assert!((f64::from(q.vertices[id][2]) - expected_z).abs() < 1e-6);
        assert!((q.vertices[id][2] - p[2]).abs() > 4e-5);
    }
}
