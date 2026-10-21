//! Independent orientation, coordinate-frame and unchanged-region checks.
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

fn volume(mesh: &PolyMesh) -> f64 {
    let t = triangulate(mesh).unwrap();
    t.mesh
        .triangles
        .iter()
        .map(|ids| {
            let [a, b, c] = ids.map(|i| t.mesh.positions[i as usize].map(f64::from));
            (a[0] * (b[1] * c[2] - b[2] * c[1])
                + a[1] * (b[2] * c[0] - b[0] * c[2])
                + a[2] * (b[0] * c[1] - b[1] * c[0]))
                / 6.
        })
        .sum()
}

fn revolve(source: &PolyMesh, direction: [f32; 3], angle: f32, segments: u32) -> PolyMesh {
    evaluate_reference(
        &plan(
            source,
            &Operation::Revolve {
                face: *source.faces.keys().next().unwrap(),
                axis_origin: [0.; 3],
                axis_direction: direction,
                angle_degrees: angle,
                segments,
            },
        )
        .unwrap(),
    )
    .unwrap()
}

#[test]
fn winding_axis_sign_and_radial_side_all_produce_outward_solids() {
    for (radial_sign, axis_sign, reversed, angle) in [
        (1., 1., false, 360.),
        (-1., 1., false, 360.),
        (1., -1., true, 360.),
        (-1., -1., true, 135.),
        (1., 1., true, 270.),
    ] {
        let mut source = profile(
            [[1., 0.], [2., 0.], [2., 1.], [1., 1.]]
                .map(|p| [p[0] * radial_sign, p[1]])
                .to_vec(),
        );
        if reversed {
            let face = source.faces.values_mut().next().unwrap();
            face.vertices.reverse();
            face.corner_uvs.reverse();
        }
        let mesh = revolve(&source, [0., axis_sign, 0.], angle, 5);
        let expected = 2.5 * (f64::from(angle).to_radians() / 5.).sin() * 3.;
        assert!((volume(&mesh) - expected).abs() < 2e-5);
        assert!(
            queries::evaluate(&mesh, &queries::Query::BoundaryLoops {})
                .unwrap()
                .edges
                .is_empty()
        );
        let chi =
            mesh.vertices.len() as isize - mesh.edges.len() as isize + mesh.faces.len() as isize;
        assert_eq!(chi, if angle == 360. { 0 } else { 2 });
    }
}

#[test]
fn translated_oblique_axis_matches_independent_radial_volume() {
    let mut source = profile(vec![[1., 0.], [2., 0.], [2., 1.], [1., 1.]]);
    for p in source.vertices.values_mut() {
        let [r, h, _] = *p;
        *p = [10. + 4. * r + 3. * h, -5. - 3. * r + 4. * h, 7.];
    }
    let plan = plan(
        &source,
        &Operation::Revolve {
            face: *source.faces.keys().next().unwrap(),
            axis_origin: [10., -5., 7.],
            axis_direction: [3., 4., 0.],
            angle_degrees: 360.,
            segments: 8,
        },
    )
    .unwrap();
    let mesh = evaluate_reference(&plan).unwrap();
    let expected = 4. * (std::f64::consts::TAU / 8.).sin() * (100. - 25.) * 5.;
    assert!((volume(&mesh) - expected).abs() < expected * 2e-6);
    let index = spatial::SpatialIndex::new(&mesh).unwrap();
    assert!(
        index
            .ray_cast([7., -9., 7.], [3., 4., 0.])
            .unwrap()
            .is_none()
    );
}

#[test]
fn a_small_positive_bore_is_not_welded_to_the_axis() {
    let radius = 0.000_000_5;
    let source = profile(vec![[radius, 0.], [1., 0.], [1., 1.], [radius, 1.]]);
    let mesh = revolve(&source, [0., 1., 0.], 360., 8);
    assert_eq!(mesh.vertices.len(), 32);
    assert!(mesh.vertices.values().all(|p| p[0] != 0. || p[2] != 0.));
    assert_eq!(
        mesh.vertices.len() as isize - mesh.edges.len() as isize + mesh.faces.len() as isize,
        0
    );
    assert!(
        spatial::SpatialIndex::new(&mesh)
            .unwrap()
            .ray_cast([0., -1., 0.], [0., 1., 0.])
            .unwrap()
            .is_none()
    );
}

#[test]
fn equivalent_distant_axis_origin_cannot_silently_distort_the_solid() {
    let mut source = profile(vec![[1., 0.], [2., 0.], [2., 1.], [1., 1.]]);
    for p in source.vertices.values_mut() {
        let [r, h, _] = *p;
        *p = [4. * r + 3. * h, -3. * r + 4. * h, 0.];
    }
    let face = *source.faces.keys().next().unwrap();
    let op = |origin| Operation::Revolve {
        face,
        axis_origin: origin,
        axis_direction: [3., 4., 0.],
        angle_degrees: 360.,
        segments: 8,
    };
    let expected = evaluate_reference(&plan(&source, &op([0.; 3])).unwrap()).unwrap();
    for offset in [100_000., 1_000_000., 10_000_000.] {
        // Rejecting an unrepresentable affine recipe is permitted; publishing a
        // materially different shape for the same geometric axis is not.
        if let Ok(p) = plan(&source, &op([3. * offset, 4. * offset, 0.])) {
            let actual = evaluate_reference(&p).unwrap();
            for (id, point) in &actual.vertices {
                for (k, coordinate) in point.iter().enumerate() {
                    assert!(
                        (coordinate - expected.vertices[id][k]).abs() < 1e-4,
                        "offset={offset}, vertex={id:?}, actual={point:?}, expected={:?}",
                        expected.vertices[id]
                    );
                }
            }
        }
    }
}

#[test]
fn unrelated_component_and_source_remain_unchanged() {
    let mut source = profile(vec![[1., 0.], [2., 0.], [2., 1.], [1., 1.]]);
    let face = *source.faces.keys().next().unwrap();
    let ids = [VertexId(100), VertexId(101), VertexId(102)];
    for (id, p) in ids
        .into_iter()
        .zip([[20., 0., 0.], [21., 0., 0.], [20., 1., 0.]])
    {
        source.vertices.insert(id, p);
    }
    source.faces.insert(
        FaceId(103),
        PolyFace {
            quad_diagonal: None,
            shading: Default::default(),
            vertices: ids.to_vec(),
            corner_uvs: vec![[0.2, 0.3], [0.8, 0.1], [0.3, 0.9]],
            material: 17,
            hole_starts: vec![],
            hole_names: vec![],
        },
    );
    for (i, mut vertices) in [[ids[0], ids[1]], [ids[1], ids[2]], [ids[2], ids[0]]]
        .into_iter()
        .enumerate()
    {
        vertices.sort();
        source.edges.insert(
            EdgeId(104 + i as u64),
            PolyEdge {
                vertices,
                seam: true,
                crease: 0.75,
            },
        );
    }
    source.next_id = 107;
    let before = source.clone();
    let p = plan(
        &source,
        &Operation::Revolve {
            face,
            axis_origin: [0.; 3],
            axis_direction: [0., 1., 0.],
            angle_degrees: 360.,
            segments: 8,
        },
    )
    .unwrap();
    let result = evaluate_reference(&p).unwrap();
    assert_eq!(source, before);
    assert_eq!(result.faces[&FaceId(103)], before.faces[&FaceId(103)]);
    for id in ids {
        assert_eq!(result.vertices[&id], before.vertices[&id]);
    }
    for id in 104..107 {
        assert_eq!(result.edges[&EdgeId(id)], before.edges[&EdgeId(id)]);
    }
    assert!(!p.output_roles["faces"].contains(&FaceId(103)));
    assert_eq!(p.provenance[&FaceId(103)], vec![FaceId(103)]);
}
