use mesh_model::*;
fn cube() -> PolyMesh {
    evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box { size: [2.; 3] }),
        )
        .unwrap(),
    )
    .unwrap()
}
fn eval(m: &PolyMesh, op: Operation) -> PolyMesh {
    evaluate_reference(&plan(m, &op).unwrap()).unwrap()
}
fn faces(m: &PolyMesh) -> Vec<FaceId> {
    m.faces.keys().copied().collect()
}
fn volume(m: &PolyMesh) -> f64 {
    let t = triangulate(m).unwrap();
    t.mesh
        .triangles
        .iter()
        .map(|tri| {
            let [a, b, c] = tri.map(|i| t.mesh.positions[i as usize].map(f64::from));
            (a[0] * (b[1] * c[2] - b[2] * c[1])
                + a[1] * (b[2] * c[0] - b[0] * c[2])
                + a[2] * (b[0] * c[1] - b[1] * c[0]))
                / 6.
        })
        .sum()
}
#[test]
fn mirror_reverses_winding_preserves_metadata_and_never_welds() {
    let mut m = cube();
    for p in m.vertices.values_mut() {
        p[0] += 3.;
    }
    let f = *m.faces.keys().next().unwrap();
    m.faces.get_mut(&f).unwrap().quad_diagonal = Some(QuadDiagonal::OneThree);
    m.faces.get_mut(&f).unwrap().material = 7;
    m.faces.get_mut(&f).unwrap().shading = FaceShading::Smooth;
    let e = *m.edges.keys().next().unwrap();
    m.edges.get_mut(&e).unwrap().seam = true;
    m.edges.get_mut(&e).unwrap().crease = 1.;
    for keep_original in [false, true] {
        let p = plan(
            &m,
            &Operation::Mirror {
                faces: faces(&m),
                origin: [0.; 3],
                normal: [2., 0., 0.],
                keep_original,
            },
        )
        .unwrap();
        let out = evaluate_reference(&p).unwrap();
        assert!((volume(&out) - if keep_original { 16. } else { 8. }).abs() < 1e-5);
        assert_eq!(out.faces.len(), if keep_original { 12 } else { 6 });
        let reflected = *p
            .provenance
            .iter()
            .find(|(id, anc)| !m.faces.contains_key(id) && anc == &&vec![f])
            .unwrap()
            .0;
        assert_eq!(
            out.faces[&reflected].quad_diagonal,
            Some(QuadDiagonal::OneThree)
        );
        assert_eq!(out.faces[&reflected].shading, FaceShading::Smooth);
        assert_eq!(out.faces[&reflected].material, 7);
        assert_eq!(
            out.edges
                .values()
                .filter(|e| e.seam && e.crease == 1.)
                .count(),
            if keep_original { 2 } else { 1 }
        );
        validate(&out).unwrap();
    }
}
#[test]
fn arrays_have_explicit_counts_and_reject_contacts_and_partial_components() {
    let m = cube();
    let linear = eval(
        &m,
        Operation::LinearArray {
            faces: faces(&m),
            offset: [4., 0., 0.],
            count: 3,
        },
    );
    assert_eq!(linear.faces.len(), 18);
    assert!((volume(&linear) - 24.).abs() < 1e-5);
    let unchanged = eval(
        &m,
        Operation::LinearArray {
            faces: faces(&m),
            offset: [0.; 3],
            count: 1,
        },
    );
    assert_eq!(unchanged, m);
    assert!(
        plan(
            &m,
            &Operation::LinearArray {
                faces: faces(&m),
                offset: [2., 0., 0.],
                count: 2
            }
        )
        .is_err()
    );
    assert!(
        plan(
            &m,
            &Operation::Mirror {
                faces: vec![faces(&m)[0]],
                origin: [0.; 3],
                normal: [1., 0., 0.],
                keep_original: true
            }
        )
        .is_err()
    );
    let mut shifted = m.clone();
    for p in shifted.vertices.values_mut() {
        p[0] += 4.;
    }
    let radial = eval(
        &shifted,
        Operation::RadialArray {
            faces: faces(&shifted),
            axis_origin: [0.; 3],
            axis_direction: [0., 0., 2.],
            step_degrees: 90.,
            count: 4,
        },
    );
    assert_eq!(radial.faces.len(), 24);
    assert!((volume(&radial) - 32.).abs() < 2e-5);
}
#[test]
fn catmull_clark_cube_independent_masks_and_complete_quad_topology() {
    let m = cube();
    let p = plan(&m, &Operation::Subdivide { faces: faces(&m) }).unwrap();
    let out = evaluate_reference(&p).unwrap();
    assert_eq!(out.faces.len(), 24);
    assert_eq!(out.vertices.len(), 26);
    assert_eq!(out.edges.len(), 48);
    for (&id, pos) in &m.vertices {
        for (k, x) in pos.iter().enumerate() {
            assert!((out.vertices[&id][k] - x * 5. / 9.).abs() < 1e-6);
        }
    }
    assert!(out.vertices.values().any(|p| *p == [0., 0., 1.]));
    assert!(out.vertices.values().any(|p| *p == [0., 0.75, 0.75]));
    assert!(
        out.faces
            .values()
            .all(|f| f.vertices.len() == 4 && f.quad_diagonal == Some(QuadDiagonal::ZeroTwo))
    );
    validate(&out).unwrap();
    // A second explicit pass is supported without flattened multilevel stencils.
    let twice = eval(&out, Operation::Subdivide { faces: faces(&out) });
    assert_eq!(twice.faces.len(), 96);
    validate(&twice).unwrap();
}
#[test]
fn binary_crease_boundary_and_uv_masks_are_explicit() {
    let mut m = cube();
    for e in m.edges.values_mut() {
        e.crease = 1.;
        e.seam = true;
    }
    let f = *m.faces.keys().next().unwrap();
    m.faces.get_mut(&f).unwrap().material = 7;
    m.faces.get_mut(&f).unwrap().shading = FaceShading::Smooth;
    let p = plan(&m, &Operation::Subdivide { faces: faces(&m) }).unwrap();
    let out = evaluate_reference(&p).unwrap();
    for (id, pos) in &m.vertices {
        assert_eq!(out.vertices[id], *pos);
    }
    assert!((volume(&out) - 8.).abs() < 1e-5);
    assert_eq!(
        out.edges
            .values()
            .filter(|e| e.crease == 1. && e.seam)
            .count(),
        24
    );
    assert_eq!(
        out.faces
            .values()
            .filter(|f| f.material == 7 && f.shading == FaceShading::Smooth)
            .count(),
        4
    );
    for (&id, parents) in &p.provenance {
        if !m.faces.contains_key(&id) {
            let parent = &m.faces[&parents[0]];
            let child = &out.faces[&id];
            assert!(
                child
                    .corner_uvs
                    .iter()
                    .all(|uv| uv.iter().all(|x| x.is_finite()))
            );
            assert!(
                child
                    .corner_uvs
                    .iter()
                    .any(|uv| parent.corner_uvs.contains(uv))
            );
        }
    }
    let mut fractional = m.clone();
    fractional.edges.values_mut().next().unwrap().crease = 0.5;
    assert!(
        plan(
            &fractional,
            &Operation::Subdivide {
                faces: faces(&fractional)
            }
        )
        .is_err()
    );
    let plane = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Plane { size: [2., 2.] }),
        )
        .unwrap(),
    )
    .unwrap();
    let smooth = eval(
        &plane,
        Operation::Subdivide {
            faces: faces(&plane),
        },
    );
    for (id, p) in &plane.vertices {
        assert!((smooth.vertices[id][0] - p[0] * 0.75).abs() < 1e-6);
        assert!((smooth.vertices[id][1] - p[1] * 0.75).abs() < 1e-6);
    }
    assert_eq!(smooth.faces.len(), 4);
    validate(&smooth).unwrap();
}
#[test]
fn support_loop_controls_subdivision_band_and_large_offset_rounding_is_rejected() {
    let m = cube();
    let seed = *m
        .edges
        .iter()
        .find(|(_, e)| {
            let [a, b] = e.vertices.map(|v| m.vertices[&v]);
            a[0] == b[0] && a[1] == b[1] && a[2] != b[2]
        })
        .unwrap()
        .0;
    let cut = eval(
        &m,
        Operation::LoopCut {
            edge: seed,
            factor: 0.5,
        },
    );
    let smooth = eval(&cut, Operation::Subdivide { faces: faces(&cut) });
    let ring = cut
        .vertices
        .iter()
        .filter(|(_, p)| p[2] == 0.)
        .collect::<Vec<_>>();
    assert_eq!(ring.len(), 4);
    for (&id, p) in ring {
        assert!((smooth.vertices[&id][0] - p[0] * 0.75).abs() < 1e-6);
        assert!((smooth.vertices[&id][1] - p[1] * 0.75).abs() < 1e-6);
        assert_eq!(smooth.vertices[&id][2], 0.);
    }
    let mut distant = m.clone();
    for p in distant.vertices.values_mut() {
        p[0] += 1e6;
    }
    assert!(
        plan(
            &distant,
            &Operation::Subdivide {
                faces: faces(&distant)
            }
        )
        .is_err()
    );
    assert!(
        plan(
            &distant,
            &Operation::LinearArray {
                faces: faces(&distant),
                offset: [5.3, 0., 0.],
                count: 2
            }
        )
        .is_err()
    );
}
