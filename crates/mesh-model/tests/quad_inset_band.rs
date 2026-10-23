use mesh_model::{quad_inset_band::*, *};
use std::collections::{BTreeMap, BTreeSet};

fn source(warped: bool) -> PolyMesh {
    let mut mesh = obj::import_obj(
        "v 0 0 0\nv 4 0 0\nv 4 2 0\nv 0 2 0\nf 1 2 3 4\n",
        &obj::ImportOptions::default(),
        1,
    )
    .unwrap()
    .mesh;
    let (&id, f) = mesh.faces.iter_mut().next().unwrap();
    if warped {
        mesh.vertices.get_mut(&f.vertices[2]).unwrap()[2] = 0.4;
    }
    f.quad_diagonal = Some(QuadDiagonal::OneThree);
    f.material = 9;
    f.shading = FaceShading::Smooth;
    f.corner_uvs = vec![[0., 0.], [2., 0.], [3., 4.], [0., 1.]];
    mesh.game_attributes.uv1.insert(
        id,
        f.corner_uvs.iter().map(|p| p.map(|x| x * 0.5)).collect(),
    );
    mesh.game_attributes.colors.insert(
        id,
        vec![
            [0., 0., 0.25, 1.],
            [1., 0., 0.25, 1.],
            [1., 1., 0.25, 1.],
            [0., 1., 0.25, 1.],
        ],
    );
    for e in mesh.edges.values_mut() {
        e.seam = true;
        e.crease = 0.4;
    }
    mesh
}
fn params(offset: f32) -> QuadInsetBandParams {
    QuadInsetBandParams {
        rings: vec![
            QuadInsetRing {
                fraction: 0.1,
                normal_offset: 0.,
            },
            QuadInsetRing {
                fraction: 0.25,
                normal_offset: offset,
            },
        ],
    }
}
fn face(mesh: &PolyMesh) -> FaceId {
    *mesh.faces.keys().next().unwrap()
}
fn area_xy(mesh: &PolyMesh, ids: &[FaceId]) -> f64 {
    ids.iter()
        .map(|id| {
            let f = &mesh.faces[id];
            (0..4)
                .map(|i| {
                    let a = mesh.vertices[&f.vertices[i]];
                    let b = mesh.vertices[&f.vertices[(i + 1) % 4]];
                    f64::from(a[0]) * f64::from(b[1]) - f64::from(a[1]) * f64::from(b[0])
                })
                .sum::<f64>()
                * 0.5
        })
        .sum()
}
#[test]
fn planar_nested_rings_have_independent_counts_areas_and_fields() {
    let source = source(false);
    let owner = face(&source);
    let plan = build(&source, &[owner], &params(0.)).unwrap();
    let mesh = evaluate_reference(&plan).unwrap();
    validate(&mesh).unwrap();
    assert_eq!(
        (mesh.vertices.len(), mesh.edges.len(), mesh.faces.len()),
        (12, 20, 9)
    );
    assert_eq!(
        mesh.vertices.len() as isize - mesh.edges.len() as isize + mesh.faces.len() as isize,
        1
    );
    assert!((area_xy(&mesh, &plan.output_roles["band_0"]) - 2.88).abs() < 2e-6);
    assert!((area_xy(&mesh, &plan.output_roles["band_1"]) - 3.12).abs() < 2e-6);
    assert!((area_xy(&mesh, &plan.output_roles["cap"]) - 2.).abs() < 2e-6);
    assert_eq!(plan.output_roles["band"].len(), 8);
    assert_eq!(plan.edge_roles["loops"].len(), 12);
    assert_eq!(plan.vertex_roles["inner"], plan.vertex_roles["loop_2"]);
    assert_eq!(plan.edge_roles["outer"], plan.edge_roles["loop_0"]);
    assert!(!mesh.faces.contains_key(&owner));
    for (id, old) in &source.edges {
        assert_eq!(mesh.edges[id], *old);
    }
    for (id, old) in &source.vertices {
        assert_eq!(mesh.vertices[id], *old);
    }
    for (&id, f) in &mesh.faces {
        assert_eq!(f.material, 9);
        assert_eq!(f.shading, FaceShading::Smooth);
        assert_eq!(f.quad_diagonal, Some(QuadDiagonal::OneThree));
        assert_eq!(plan.provenance[&id], vec![owner]);
        for (i, v) in f.vertices.iter().enumerate() {
            let p = mesh.vertices[v];
            let u = p[0] / 4.;
            let v = p[1] / 2.;
            assert!((f.corner_uvs[i][0] - (2. * u + u * v)).abs() < 2e-6);
            assert!((f.corner_uvs[i][1] - (v + 3. * u * v)).abs() < 2e-6);
            assert_eq!(
                mesh.game_attributes.uv1[&id][i],
                f.corner_uvs[i].map(|x| x * 0.5)
            );
            let color = mesh.game_attributes.colors[&id][i];
            assert!((color[0] - u).abs() < 2e-6);
            assert!((color[1] - v).abs() < 2e-6);
            assert_eq!([color[2], color[3]], [0.25, 1.]);
        }
    }
    for e in mesh
        .edges
        .values()
        .filter(|e| !source.edges.values().any(|old| old.vertices == e.vertices))
    {
        assert!(!e.seam);
        assert_eq!(e.crease, 0.);
    }
}
#[test]
fn nonplanar_chart_and_local_normal_offsets_are_independently_evaluated() {
    let source = source(true);
    let plan = build(&source, &[face(&source)], &params(-0.12)).unwrap();
    let mesh = evaluate_reference(&plan).unwrap();
    validate(&mesh).unwrap();
    for (index, fraction, offset) in [(1, 0.1f64, 0.), (2, 0.25, -0.12)] {
        let f = fraction;
        for (&id, (u, v)) in plan.vertex_roles[&format!("loop_{index}")].iter().zip([
            (f, f),
            (1. - f, f),
            (1. - f, 1. - f),
            (f, 1. - f),
        ]) {
            // z=0.4uv, x=4u,y=2v; normal=(-0.1v,-0.2u,1).
            let length = (1. + 0.01 * v * v + 0.04 * u * u).sqrt();
            let expected = [
                4. * u - offset * 0.1 * v / length,
                2. * v - offset * 0.2 * u / length,
                0.4 * u * v + offset / length,
            ];
            for (actual, expected) in mesh.vertices[&id].iter().zip(expected) {
                assert!((f64::from(*actual) - expected).abs() < 3e-7);
            }
        }
    }
    assert!(mesh.faces.values().all(|f| f.quad_diagonal.is_some()));
}
#[test]
fn invalid_or_unresolved_plans_leave_source_unchanged() {
    let source = source(false);
    let saved = source.clone();
    let owner = face(&source);
    let mut invalid_params = vec![
        QuadInsetBandParams { rings: vec![] },
        QuadInsetBandParams {
            rings: vec![
                QuadInsetRing {
                    fraction: 0.1,
                    normal_offset: 0.
                };
                17
            ],
        },
    ];
    for fraction in [0., -0.1, 0.5, f32::NAN, f32::INFINITY, 1e-12, 0.49999997] {
        invalid_params.push(QuadInsetBandParams {
            rings: vec![QuadInsetRing {
                fraction,
                normal_offset: 0.,
            }],
        });
    }
    for offset in [f32::NAN, f32::INFINITY, 2.1] {
        invalid_params.push(params(offset));
    }
    let mut p = params(0.);
    p.rings.reverse();
    invalid_params.push(p);
    let mut p = params(0.);
    p.rings[1].fraction = 0.1;
    invalid_params.push(p);
    for params in invalid_params {
        assert!(build(&source, &[owner], &params).is_err(), "{params:?}");
        assert_eq!(source, saved);
    }
    for faces in [vec![], vec![owner, owner], vec![FaceId(u64::MAX)]] {
        assert!(build(&source, &faces, &params(0.)).is_err());
        assert_eq!(source, saved);
    }
    let mut translated = source.clone();
    for p in translated.vertices.values_mut() {
        p[2] = 1e9;
    }
    let saved = translated.clone();
    assert!(build(&translated, &[owner], &params(0.)).is_err());
    assert_eq!(translated, saved);
    let mut concave = source.clone();
    let v = concave.faces[&owner].vertices[2];
    concave.vertices.insert(v, [1., 0.5, 0.]);
    let saved = concave.clone();
    assert!(build(&concave, &[owner], &params(0.)).is_err());
    assert_eq!(concave, saved);
}
#[test]
fn closed_ellipsoid_eye_and_lip_cages_survive_two_smooth_subdivisions() {
    let cube = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box { size: [2., 2., 2.] }),
        )
        .unwrap(),
    )
    .unwrap();
    let faces = cube.faces.keys().copied().collect::<Vec<_>>();
    let mut mesh = evaluate_reference(
        &plan(&cube, &Operation::SubdivideFaces { faces, segments: 3 }).unwrap(),
    )
    .unwrap();
    for p in mesh.vertices.values_mut() {
        let length = (p.iter().map(|v| v * v).sum::<f32>()).sqrt();
        *p = [p[0] / length, p[1] / length * 0.85, p[2] / length * 1.3];
    }
    for f in mesh.faces.values_mut() {
        f.quad_diagonal = Some(QuadDiagonal::ZeroTwo);
        f.shading = FaceShading::Smooth;
    }
    for e in mesh.edges.values_mut() {
        e.crease = 0.;
    }
    validate(&mesh).unwrap();
    let mut targets = BTreeMap::new();
    for (&id, f) in &mesh.faces {
        let c: [f32; 3] = std::array::from_fn(|k| {
            f.vertices.iter().map(|v| mesh.vertices[v][k]).sum::<f32>() / 4.
        });
        if c[1] > 0.5 {
            if c[2] > 0.3 && c[0].abs() > 0.3 {
                targets.insert(if c[0] < 0. { "left_eye" } else { "right_eye" }, id);
            }
            if c[2] < -0.3 && c[0].abs() < 0.1 {
                targets.insert("mouth", id);
            }
        }
    }
    assert_eq!(targets.len(), 3);
    for id in targets.values() {
        let result = build(
            &mesh,
            &[*id],
            &QuadInsetBandParams {
                rings: vec![
                    QuadInsetRing {
                        fraction: 0.08,
                        normal_offset: 0.01,
                    },
                    QuadInsetRing {
                        fraction: 0.18,
                        normal_offset: -0.04,
                    },
                    QuadInsetRing {
                        fraction: 0.28,
                        normal_offset: -0.1,
                    },
                ],
            },
        )
        .unwrap();
        mesh = evaluate_reference(&result).unwrap();
    }
    assert_eq!(mesh.faces.len(), 90);
    fn check(mesh: &PolyMesh) {
        validate(mesh).unwrap();
        assert!(
            mesh.faces
                .values()
                .all(|f| f.vertices.len() == 4 && f.hole_starts.is_empty())
        );
        let vertices = mesh
            .faces
            .values()
            .flat_map(|f| f.vertices.iter().copied())
            .collect::<BTreeSet<_>>();
        assert_eq!(vertices.len(), mesh.vertices.len());
        for e in mesh.edges.values() {
            assert_eq!(
                mesh.faces
                    .values()
                    .filter(|f| f.vertices.contains(&e.vertices[0])
                        && f.vertices.contains(&e.vertices[1]))
                    .count(),
                2
            );
        }
        assert_eq!(
            mesh.vertices.len() as isize - mesh.edges.len() as isize + mesh.faces.len() as isize,
            2
        );
    }
    check(&mesh);
    for count in [360, 1440] {
        let faces = mesh.faces.keys().copied().collect();
        mesh = evaluate_reference(&plan(&mesh, &Operation::Subdivide { faces }).unwrap()).unwrap();
        assert_eq!(mesh.faces.len(), count);
        check(&mesh);
    }
}

#[test]
fn outer_corner_fields_retain_bits_across_extreme_dynamic_ranges() {
    let mut mesh = source(false);
    let id = face(&mesh);
    let values = vec![[1e20, -0.], [1., -0.], [3., 1.], [4., 2.]];
    mesh.faces.get_mut(&id).unwrap().corner_uvs = values.clone();
    mesh.game_attributes.uv1.insert(id, values.clone());
    let p = build(&mesh, &[id], &params(0.)).unwrap();
    let result = evaluate_reference(&p).unwrap();
    for face in result.faces.values() {
        for (i, v) in face.vertices.iter().enumerate() {
            if let Some(j) = mesh.faces[&id].vertices.iter().position(|old| old == v) {
                assert_eq!(
                    face.corner_uvs[i].map(f32::to_bits),
                    values[j].map(f32::to_bits)
                );
            }
        }
    }
    for (id, face) in &result.faces {
        for (i, v) in face.vertices.iter().enumerate() {
            if let Some(j) = mesh
                .faces
                .values()
                .next()
                .unwrap()
                .vertices
                .iter()
                .position(|old| old == v)
            {
                assert_eq!(
                    result.game_attributes.uv1[id][i].map(f32::to_bits),
                    values[j].map(f32::to_bits)
                );
            }
        }
    }
}
