use mesh_model::*;
fn profile(points: Vec<[f32; 2]>) -> PolyMesh {
    evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Profile {
                profile: Profile {
                    outer: ProfileShape::Polygon { points },
                    holes: vec![],
                },
            }),
        )
        .unwrap(),
    )
    .unwrap()
}
fn operation(m: &PolyMesh, angle: f32, segments: u32) -> Operation {
    Operation::Revolve {
        face: *m.faces.keys().next().unwrap(),
        axis_origin: [0.; 3],
        axis_direction: [0., 1., 0.],
        angle_degrees: angle,
        segments,
    }
}
fn volume(m: &PolyMesh) -> f64 {
    let t = triangulate(m).unwrap().mesh;
    t.triangles
        .iter()
        .map(|tri| {
            let [a, b, c] = tri.map(|i| t.positions[i as usize].map(f64::from));
            (a[0] * (b[1] * c[2] - b[2] * c[1])
                + a[1] * (b[2] * c[0] - b[0] * c[2])
                + a[2] * (b[0] * c[1] - b[1] * c[0]))
                / 6.
        })
        .sum()
}
fn close(a: f64, b: f64) {
    assert!((a - b).abs() < b.abs() * 2e-6 + 1e-7, "{a} != {b}");
}
#[test]
fn annulus_full_and_partial_have_sampled_volume_and_semantic_roles() {
    let source = profile(vec![[1., 0.], [3., 0.], [3., 2.], [1., 2.]]);
    for (angle, n) in [(360., 16), (180., 16), (90., 8)] {
        let before = source.clone();
        let p = plan(&source, &operation(&source, angle, n)).unwrap();
        let m = evaluate_reference(&p).unwrap();
        close(
            volume(&m),
            n as f64 / 2. * (f64::from(angle).to_radians() / n as f64).sin() * 16.,
        );
        assert_eq!(source, before);
        assert_eq!(p.output_roles["sides"].len(), 4 * n as usize);
        assert_eq!(
            p.output_roles["start_cap"].len(),
            usize::from(angle != 360.)
        );
        for i in 0..4 {
            assert_eq!(
                p.output_roles[&format!("surfaces.edge_{i}")].len(),
                n as usize
            );
        }
        assert!(!m.faces.contains_key(source.faces.keys().next().unwrap()));
        assert_eq!(
            m.vertices.len(),
            4 * (n as usize + usize::from(angle != 360.))
        );
    }
}
#[test]
fn stepped_bushing_preserves_material_uv_seam_and_edge_flags() {
    let mut source = profile(vec![
        [1., 0.],
        [3., 0.],
        [3., 1.],
        [2., 1.],
        [2., 4.],
        [1., 4.],
    ]);
    for f in source.faces.values_mut() {
        f.material = 7;
    }
    for e in source.edges.values_mut() {
        e.crease = 0.75;
    }
    let p = plan(&source, &operation(&source, 360., 16)).unwrap();
    let m = evaluate_reference(&p).unwrap();
    close(
        volume(&m),
        8. * (std::f64::consts::TAU / 16.).sin() * (8. + 3. * 3.),
    );
    assert!(m.faces.values().all(|f| f.material == 7));
    assert_eq!(
        m.edges.values().filter(|e| e.crease == 0.75).count(),
        6 * 16
    );
    assert!(m.edges.values().filter(|e| e.seam).count() >= 6);
    for edge in m.edges.values().filter(|e| e.seam && e.crease == 0.75) {
        for v in edge.vertices {
            let us = m
                .faces
                .values()
                .flat_map(|f| f.vertices.iter().zip(&f.corner_uvs))
                .filter(|(id, _)| **id == v)
                .map(|(_, uv)| uv[0])
                .collect::<Vec<_>>();
            assert!(us.contains(&0.) && us.contains(&1.));
        }
    }
}
#[test]
fn poles_are_shared_and_axis_edges_do_not_generate_degenerate_faces() {
    for (points, expected) in [
        (vec![[0., 0.], [2., 0.], [2., 3.], [0., 3.]], 12.),
        (vec![[0., 0.], [2., 0.], [0., 3.]], 4.),
    ] {
        let source = profile(points);
        let p = plan(&source, &operation(&source, 360., 16)).unwrap();
        let m = evaluate_reference(&p).unwrap();
        close(
            volume(&m),
            8. * (std::f64::consts::TAU / 16.).sin() * expected,
        );
        assert_eq!(
            m.vertices
                .values()
                .filter(|v| v[0] == 0. && v[2] == 0.)
                .count(),
            2
        );
        assert!(m.faces.values().all(|f| {
            f.vertices
                .iter()
                .collect::<std::collections::BTreeSet<_>>()
                .len()
                == f.vertices.len()
        }));
    }
}
#[test]
fn invalid_numeric_axis_and_crossing_contracts_are_explicit_errors() {
    let source = profile(vec![[1., 0.], [2., 0.], [2., 1.], [1., 1.]]);
    for (angle, n) in [
        (0., 16),
        (-1., 16),
        (361., 16),
        (f32::NAN, 16),
        (360., 2),
        (360., 65),
    ] {
        assert!(plan(&source, &operation(&source, angle, n)).is_err());
    }
    let mut op = operation(&source, 360., 16);
    if let Operation::Revolve { axis_direction, .. } = &mut op {
        *axis_direction = [0.; 3];
    }
    assert!(plan(&source, &op).is_err());
    let crossing = profile(vec![[-1., 0.], [2., 0.], [2., 1.], [-1., 1.]]);
    assert!(plan(&crossing, &operation(&crossing, 360., 16)).is_err());
    let one_pole = profile(vec![[0., 0.], [2., 0.], [1., 1.]]);
    assert!(plan(&one_pole, &operation(&one_pole, 360., 16)).is_err());
}

#[test]
fn every_generated_uv_discontinuity_has_an_explicit_seam() {
    let source = profile(vec![[1., 0.], [3., 0.], [3., 2.], [1., 2.]]);
    for angle in [180., 360.] {
        let m =
            evaluate_reference(&plan(&source, &operation(&source, angle, 12)).unwrap()).unwrap();
        for edge in m.edges.values() {
            let charts = m
                .faces
                .values()
                .filter_map(|f| {
                    let a = f.vertices.iter().position(|v| *v == edge.vertices[0])?;
                    let b = f.vertices.iter().position(|v| *v == edge.vertices[1])?;
                    ((a + 1) % f.vertices.len() == b || (b + 1) % f.vertices.len() == a)
                        .then_some([f.corner_uvs[a], f.corner_uvs[b]])
                })
                .collect::<Vec<_>>();
            assert_eq!(charts.len(), 2);
            if charts[0] != charts[1] {
                assert!(edge.seam);
            }
        }
    }
}
