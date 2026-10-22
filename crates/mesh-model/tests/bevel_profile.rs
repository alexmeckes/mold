use mesh_model::*;
fn prism(shear: f32) -> (PolyMesh, EdgeId) {
    let mut m = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box { size: [4., 4., 3.] }),
        )
        .unwrap(),
    )
    .unwrap();
    for p in m.vertices.values_mut() {
        p[0] += shear * p[1];
    }
    let edge = *m
        .edges
        .iter()
        .find(|(_, e)| {
            e.vertices
                .iter()
                .all(|v| m.vertices[v][1] == -2. && m.vertices[v][0] == -2. - 2. * shear)
        })
        .unwrap()
        .0;
    validate(&m).unwrap();
    (m, edge)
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
fn arbitrary_dihedral_circular_profile_has_independent_polygonal_cut_volume() {
    for shear in [0., 0.5, -0.5] {
        let (m, edge) = prism(shear);
        let theta = (f64::from(shear) / (1. + f64::from(shear).powi(2)).sqrt()).acos();
        for segments in [1, 2, 4, 8, 16] {
            let width = 0.4;
            let p = plan(
                &m,
                &Operation::BevelProfile {
                    edges: vec![edge],
                    width,
                    segments,
                    attribute_policy: Default::default(),
                },
            )
            .unwrap();
            let out = evaluate_reference(&p).unwrap();
            validate(&out).unwrap();
            let w = f64::from(width);
            let phi = std::f64::consts::PI - theta;
            let radius = w * (theta / 2.).tan();
            let cut = 0.5 * w * w * theta.sin()
                - 0.5
                    * radius
                    * radius
                    * (f64::from(segments) * (phi / f64::from(segments)).sin() - phi.sin());
            assert!(
                (volume(&out) - (48. - 3. * cut)).abs() < 2e-5,
                "shear{shear} n{segments} {} expected{}",
                volume(&out),
                48. - 3. * cut
            );
            assert_eq!(p.output_roles["bevel_faces"].len(), segments as usize);
            assert_eq!(p.output_roles["modified_faces"].len(), 4);
            assert_eq!(out.vertices.len(), m.vertices.len() + 2 * segments as usize);
            for f in &p.output_roles["bevel_faces"] {
                assert_eq!(p.provenance[f].len(), 2);
                assert_eq!(out.faces[f].vertices.len(), 4);
            }
            assert!(
                p.positions
                    .iter()
                    .filter(|r| !m.vertices.contains_key(&r.vertex))
                    .all(|r| r.terms.len() == 3 && r.offset == [0.; 3])
            );
        }
    }
}
#[test]
fn rejects_unsupported_joins_tapers_protected_edges_and_parameter_ranges() {
    let (m, edge) = prism(0.5);
    let before = m.clone();
    for (edges, width, segments) in [
        (vec![edge], 0., 4),
        (vec![edge], 0.4, 0),
        (vec![edge], 0.4, 17),
        (vec![edge], 10., 4),
        (vec![edge, edge], 0.4, 4),
    ] {
        assert!(
            plan(
                &m,
                &Operation::BevelProfile {
                    edges,
                    width,
                    segments,
                    attribute_policy: Default::default(),
                }
            )
            .is_err()
        );
    }
    assert_eq!(m, before);
    let mut protected = m.clone();
    protected.edges.get_mut(&edge).unwrap().crease = 0.5;
    assert!(
        plan(
            &protected,
            &Operation::BevelProfile {
                edges: vec![edge],
                width: 0.4,
                segments: 4,
                attribute_policy: Default::default(),
            }
        )
        .is_err()
    );
    let mut taper = m.clone();
    for v in taper.vertices.values_mut() {
        if v[2] > 0. {
            v[0] += 0.2;
        }
    }
    assert!(
        plan(
            &taper,
            &Operation::BevelProfile {
                edges: vec![edge],
                width: 0.4,
                segments: 4,
                attribute_policy: Default::default(),
            }
        )
        .is_err()
    );
}
#[test]
fn old_connected_bevel_keeps_its_existing_scope() {
    let (m, edge) = prism(0.);
    assert!(
        plan(
            &m,
            &Operation::BevelEdges {
                edges: vec![edge],
                width: 0.2
            }
        )
        .is_ok()
    );
    let (m, edge) = prism(0.5);
    assert!(
        plan(
            &m,
            &Operation::BevelEdges {
                edges: vec![edge],
                width: 0.2
            }
        )
        .is_err()
    );
    assert!(
        plan(
            &m,
            &Operation::BevelProfile {
                edges: vec![edge],
                width: 0.2,
                segments: 4,
                attribute_policy: Default::default(),
            }
        )
        .is_ok()
    );
}
#[test]
fn shading_and_material_policies_are_preserved_without_invented_creases() {
    let (mut m, edge) = prism(0.5);
    let ends = m.edges[&edge].vertices;
    let adjacent = m
        .faces
        .iter()
        .filter(|(_, f)| ends.iter().all(|v| f.vertices.contains(v)))
        .map(|(&id, _)| id)
        .collect::<Vec<_>>();
    m.faces.get_mut(&adjacent[0]).unwrap().shading = FaceShading::Smooth;
    m.faces.get_mut(&adjacent[0]).unwrap().material = 9;
    m.faces.get_mut(&adjacent[1]).unwrap().shading = FaceShading::Flat;
    let p = plan(
        &m,
        &Operation::BevelProfile {
            edges: vec![edge],
            width: 0.3,
            segments: 4,
            attribute_policy: Default::default(),
        },
    )
    .unwrap();
    let out = evaluate_reference(&p).unwrap();
    for f in &p.output_roles["bevel_faces"] {
        assert_eq!(out.faces[f].shading, FaceShading::Smooth);
        assert_eq!(out.faces[f].material, 9);
    }
    for f in &p.output_roles["modified_faces"] {
        assert_eq!(out.faces[f].shading, m.faces[f].shading);
        assert_eq!(out.faces[f].material, m.faces[f].material);
        assert!(out.faces[f].quad_diagonal.is_none());
    }
    assert!(out.edges.values().all(|e| e.crease == 0.));
}
