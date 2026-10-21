use mesh_model::*;
fn section(scale: f32, origin: [f32; 3], hollow: bool) -> LoftSection {
    LoftSection {
        profile: Profile {
            outer: ProfileShape::Rectangle {
                center: [0.; 2],
                size: [2. * scale; 2],
            },
            holes: if hollow {
                vec![ProfileHole {
                    name: "bore".into(),
                    shape: ProfileShape::Rectangle {
                        center: [0.; 2],
                        size: [scale; 2],
                    },
                }]
            } else {
                vec![]
            },
        },
        origin,
        axis_u: [1., 0., 0.],
        axis_v: [0., 1., 0.],
        seam_offsets: vec![],
    }
}
fn build(sections: Vec<LoftSection>) -> (PolyMesh, OperationPlan) {
    let p = plan(
        &PolyMesh::default(),
        &Operation::Loft {
            sections,
            material: 9,
        },
    )
    .unwrap();
    (evaluate_reference(&p).unwrap(), p)
}
fn volume(m: &PolyMesh) -> f64 {
    let mesh = triangulate(m).unwrap().mesh;
    mesh.triangles
        .iter()
        .map(|tri| {
            let [a, b, c] = tri.map(|i| mesh.positions[i as usize].map(f64::from));
            (a[0] * (b[1] * c[2] - b[2] * c[1])
                + a[1] * (b[2] * c[0] - b[0] * c[2])
                + a[2] * (b[0] * c[1] - b[1] * c[0]))
                / 6.
        })
        .sum()
}
// Independent surface integral directly over input rectangle sections, without
// model triangulation or generated recipe/topology data. Caps use their planar
// area vectors; side triangles use the specified canonical panel diagonal.
fn rectangle_reference(sections: &[LoftSection]) -> f64 {
    fn determinant(a: [f64; 3], b: [f64; 3], c: [f64; 3]) -> f64 {
        a[0] * (b[1] * c[2] - b[2] * c[1])
            + a[1] * (b[2] * c[0] - b[0] * c[2])
            + a[2] * (b[0] * c[1] - b[1] * c[0])
    }
    fn loops(s: &LoftSection) -> Vec<Vec<[f64; 2]>> {
        std::iter::once(&s.profile.outer)
            .chain(s.profile.holes.iter().map(|h| &h.shape))
            .enumerate()
            .map(|(i, shape)| {
                let ProfileShape::Rectangle { center, size } = shape else {
                    panic!("rectangle reference only")
                };
                let [x, y] = center.map(f64::from);
                let [w, h] = size.map(|x| f64::from(x) / 2.);
                let mut points = vec![
                    [x - w, y - h],
                    [x + w, y - h],
                    [x + w, y + h],
                    [x - w, y + h],
                ];
                if i > 0 {
                    points.reverse();
                }
                points.rotate_left(s.seam_offsets.get(i).copied().unwrap_or(0) as usize);
                points
            })
            .collect()
    }
    fn world(s: &LoftSection, p: [f64; 2]) -> [f64; 3] {
        std::array::from_fn(|i| {
            f64::from(s.origin[i]) + f64::from(s.axis_u[i]) * p[0] + f64::from(s.axis_v[i]) * p[1]
        })
    }
    let mut sum = 0.;
    for pair in sections.windows(2) {
        for (a, b) in loops(&pair[0]).iter().zip(loops(&pair[1])) {
            for i in 0..a.len() {
                let j = (i + 1) % a.len();
                let [x, y, z, w] = [
                    world(&pair[0], a[i]),
                    world(&pair[0], a[j]),
                    world(&pair[1], b[j]),
                    world(&pair[1], b[i]),
                ];
                sum += (determinant(x, y, z) + determinant(x, z, w)) / 6.;
            }
        }
    }
    for (index, sign) in [(0, -1.), (sections.len() - 1, 1.)] {
        let s = &sections[index];
        let area = loops(s)
            .iter()
            .map(|ring| {
                (0..ring.len())
                    .map(|i| {
                        let j = (i + 1) % ring.len();
                        ring[i][0] * ring[j][1] - ring[i][1] * ring[j][0]
                    })
                    .sum::<f64>()
                    / 2.
            })
            .sum::<f64>();
        sum += sign
            * area
            * determinant(
                s.origin.map(f64::from),
                s.axis_u.map(f64::from),
                s.axis_v.map(f64::from),
            )
            / 3.;
    }
    sum
}
#[test]
fn straight_tapered_and_reversed_hollow_lofts_have_analytic_volume() {
    for (sections, expected) in [
        (
            vec![
                section(1., [0., 0., 0.], true),
                section(1., [0., 0., 4.], true),
            ],
            12.,
        ),
        (
            vec![
                section(1., [0., 0., 0.], true),
                section(0.5, [0., 0., 3.], true),
            ],
            5.25,
        ),
        (
            vec![
                section(1., [0., 0., 4.], true),
                section(1., [0., 0., 0.], true),
            ],
            12.,
        ),
    ] {
        let (m, p) = build(sections);
        assert!((volume(&m) - expected).abs() < 1e-6);
        assert_eq!(m.faces.len(), 10);
        assert_eq!(p.output_roles["hole_walls.bore"].len(), 4);
        assert_eq!(
            m.faces
                .values()
                .filter(|f| !f.hole_starts.is_empty())
                .count(),
            2
        );
        assert!(m.faces.values().all(|f| f.material == 9));
        assert_eq!(
            m.vertices.len() as isize - m.edges.len() as isize + m.faces.len() as isize - 2,
            0
        );
    }
}
#[test]
fn three_section_bent_smaller_rotated_hollow_outlet_has_valid_folded_quads() {
    let mut mid = section(1., [0., 0., 3.], true);
    let mut end = section(0.75, [2., 0., 6.], true);
    let a = 20f32.to_radians();
    mid.axis_u = [a.cos(), 0., -a.sin()];
    let b = 35f32.to_radians();
    let t = 15f32.to_radians();
    end.axis_u = [b.cos() * t.cos(), t.sin(), -b.sin() * t.cos()];
    end.axis_v = [-b.cos() * t.sin(), t.cos(), b.sin() * t.sin()];
    let sections = vec![section(1., [0.; 3], true), mid, end];
    let expected = rectangle_reference(&sections);
    let (m, p) = build(sections);
    assert!((volume(&m) - expected).abs() < expected.abs() * 2e-6);
    assert!(volume(&m) > 10. && volume(&m) < 25.);
    assert_eq!(p.output_roles["outer_walls"].len(), 8);
    assert_eq!(p.output_roles["hole_walls.bore"].len(), 8);
    assert!(
        p.output_roles["outer_walls"]
            .iter()
            .all(|id| m.faces[id].quad_diagonal.is_some())
    );
    assert!(
        spatial::SpatialIndex::new(&m)
            .unwrap()
            .ray_cast([0., 0., -1.], [0., 0., 1.])
            .unwrap()
            .unwrap()
            .distance
            > 2.
    );
    assert_eq!(spatial::check_intersections(&m).unwrap().len(), 0);
}
#[test]
fn seam_offsets_are_explicit_and_all_uv_discontinuities_are_marked() {
    let mut top = section(1., [0., 0., 4.], true);
    top.seam_offsets = vec![0, 0];
    let (m, _) = build(vec![section(1., [0.; 3], true), top]);
    for e in m.edges.values() {
        let mut charts = vec![];
        for f in m.faces.values() {
            for (a, b) in f.boundary_corner_pairs().unwrap() {
                if [f.vertices[a], f.vertices[b]] == e.vertices {
                    charts.push([f.corner_uvs[a], f.corner_uvs[b]]);
                } else if [f.vertices[b], f.vertices[a]] == e.vertices {
                    charts.push([f.corner_uvs[b], f.corner_uvs[a]]);
                }
            }
        }
        assert_eq!(charts.len(), 2);
        if charts[0] != charts[1] {
            assert!(e.seam);
        }
    }
    let mut shifted = section(1., [0., 0., 4.], false);
    shifted.profile.outer = ProfileShape::Polygon {
        points: vec![[-1., 1.], [-1., -1.], [1., -1.], [1., 1.]],
    };
    shifted.seam_offsets = vec![1];
    let (twisted, _) = build(vec![section(1., [0.; 3], false), shifted]);
    assert!((volume(&twisted) - 16.).abs() < 1e-6);
}
#[test]
fn malformed_correspondence_frames_and_fold_contacts_reject() {
    let first = section(1., [0.; 3], true);
    let mut cases = vec![];
    let mut other = section(1., [0., 0., 3.], true);
    other.profile.holes[0].name = "other".into();
    cases.push(other);
    let mut other = section(1., [0., 0., 3.], true);
    other.profile.outer = ProfileShape::Circle {
        center: [0.; 2],
        radius: 1.,
        segments: 8,
    };
    cases.push(other);
    let mut other = section(1., [0., 0., 3.], true);
    other.seam_offsets = vec![4, 0];
    cases.push(other);
    let mut other = section(1., [0., 0., 3.], true);
    other.axis_u = [2., 0., 0.];
    cases.push(other);
    let mut other = section(1., [0., 0., 3.], true);
    other.origin = [f32::NAN, 0., 3.];
    cases.push(other);
    cases.push(section(1., [0.; 3], true));
    cases.push(section(1., [3., 0., 0.], true));
    for other in cases {
        assert!(
            plan(
                &PolyMesh::default(),
                &Operation::Loft {
                    sections: vec![first.clone(), other],
                    material: 0
                }
            )
            .is_err()
        );
    }
    let mut end = section(1., [0., 0., 2.], true);
    end.axis_u = [-1., 0., 0.];
    end.axis_v = [0., -1., 0.];
    assert!(
        plan(
            &PolyMesh::default(),
            &Operation::Loft {
                sections: vec![first.clone(), end],
                material: 0
            }
        )
        .is_err()
    );
    for n in [0, 1, 33] {
        assert!(
            plan(
                &PolyMesh::default(),
                &Operation::Loft {
                    sections: vec![first.clone(); n],
                    material: 0
                }
            )
            .is_err()
        );
    }
}
#[test]
fn append_preserves_source_and_rejects_contact_or_far_offset_distortion() {
    let (base, _) = build(vec![
        section(1., [0.; 3], false),
        section(1., [0., 0., 2.], false),
    ]);
    let before = base.clone();
    let p = plan(
        &base,
        &Operation::Loft {
            sections: vec![
                section(1., [4., 0., 0.], false),
                section(1., [4., 0., 2.], false),
            ],
            material: 3,
        },
    )
    .unwrap();
    let out = evaluate_reference(&p).unwrap();
    for (id, f) in &base.faces {
        assert_eq!(&out.faces[id], f);
    }
    for (id, p) in &base.vertices {
        assert_eq!(&out.vertices[id], p);
    }
    assert_eq!(base, before);
    assert!(
        p.output_roles["faces"]
            .iter()
            .all(|id| !base.faces.contains_key(id))
    );
    assert!(
        plan(
            &base,
            &Operation::Loft {
                sections: vec![
                    section(1., [0.; 3], false),
                    section(1., [0., 0., 2.], false)
                ],
                material: 3
            }
        )
        .is_err()
    );
    let mut a = section(1., [1e7, 0., 0.], false);
    let mut b = section(1., [1e7, 0., 3.], false);
    let t = 20f32.to_radians();
    a.axis_u = [t.cos(), t.sin(), 0.];
    a.axis_v = [-t.sin(), t.cos(), 0.];
    b.axis_u = a.axis_u;
    b.axis_v = a.axis_v;
    assert!(
        plan(
            &PolyMesh::default(),
            &Operation::Loft {
                sections: vec![a, b],
                material: 0
            }
        )
        .is_err()
    );
}
