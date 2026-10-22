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
fn subdiv(m: &PolyMesh, decay: f32) -> PolyMesh {
    evaluate_reference(
        &plan(
            m,
            &Operation::SubdivideSemiSharp {
                faces: m.faces.keys().copied().collect(),
                decay,
            },
        )
        .unwrap(),
    )
    .unwrap()
}
#[test]
fn fractional_corner_masks_decay_without_changing_legacy_contract() {
    let mut m = cube();
    for e in m.edges.values_mut() {
        e.crease = 0.5;
        e.seam = true;
    }
    for (&id, f) in &m.faces {
        m.game_attributes.uv1.insert(
            id,
            (0..f.vertices.len())
                .map(|i| [i as f32, id.0 as f32])
                .collect(),
        );
        m.game_attributes
            .colors
            .insert(id, vec![[0.2, 0.3, 0.4, 1.]; f.vertices.len()]);
    }
    assert!(
        plan(
            &m,
            &Operation::Subdivide {
                faces: m.faces.keys().copied().collect()
            }
        )
        .is_err()
    );
    let out = subdiv(&m, 0.25);
    for (&id, p) in &m.vertices {
        for (actual, original) in out.vertices[&id].iter().zip(p) {
            assert!((actual - original * 7. / 9.).abs() < 1e-6);
        }
    }
    assert_eq!(
        out.edges
            .values()
            .filter(|e| e.crease == 0.25 && e.seam)
            .count(),
        24
    );
    assert_eq!(out.game_attributes.uv1.len(), 24);
    assert_eq!(out.game_attributes.colors.len(), 24);
    let again = subdiv(&out, 0.25);
    assert!(again.edges.values().all(|e| e.crease == 0.));
    assert_eq!(again.edges.values().filter(|e| e.seam).count(), 48);
}
#[test]
fn zero_and_permanent_binary_masks_match_legacy_exactly() {
    for sharpness in [0., 1.] {
        let mut m = cube();
        for e in m.edges.values_mut() {
            e.crease = sharpness;
        }
        let old = evaluate_reference(
            &plan(
                &m,
                &Operation::Subdivide {
                    faces: m.faces.keys().copied().collect(),
                },
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(subdiv(&m, 0.), old);
    }
}
#[test]
fn unequal_sharpness_blends_two_strongest_crease_mask_and_boundary_stays_hard() {
    let mut m = cube();
    let v = *m.vertices.keys().next().unwrap();
    let edges = m
        .edges
        .iter()
        .filter(|(_, e)| e.vertices.contains(&v))
        .map(|(&id, _)| id)
        .collect::<Vec<_>>();
    m.edges.get_mut(&edges[0]).unwrap().crease = 0.8;
    m.edges.get_mut(&edges[1]).unwrap().crease = 0.4;
    let neighbors = edges[..2]
        .iter()
        .map(|id| *m.edges[id].vertices.iter().find(|x| **x != v).unwrap())
        .collect::<Vec<_>>();
    let out = subdiv(&m, 0.1);
    for k in 0..3 {
        let crease = m.vertices[&v][k] * 0.75
            + (m.vertices[&neighbors[0]][k] + m.vertices[&neighbors[1]][k]) * 0.125;
        let expected = m.vertices[&v][k] * 5. / 9. * 0.6 + crease * 0.4;
        assert!((out.vertices[&v][k] - expected).abs() < 1e-6);
    }
    let plane = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Plane { size: [2.; 2] }),
        )
        .unwrap(),
    )
    .unwrap();
    let boundary = subdiv(&plane, 0.5);
    assert_eq!(boundary.faces.len(), 4);
    assert!(boundary.vertices.values().all(|p| p[2] == 0.));
    let before = m.clone();
    assert!(
        plan(
            &m,
            &Operation::SubdivideSemiSharp {
                faces: m.faces.keys().copied().collect(),
                decay: f32::NAN
            }
        )
        .is_err()
    );
    assert_eq!(m, before);
}

#[test]
fn valid_large_constant_uvs_do_not_overflow_or_drift() {
    let mut m = cube();
    for f in m.faces.values_mut() {
        f.corner_uvs.fill([3e38, -3e38]);
    }
    let out = subdiv(&m, 0.3);
    assert!(
        out.faces
            .values()
            .all(|f| f.corner_uvs.iter().all(|uv| *uv == [3e38, -3e38]))
    );
    let legacy = evaluate_reference(
        &plan(
            &m,
            &Operation::Subdivide {
                faces: m.faces.keys().copied().collect(),
            },
        )
        .unwrap(),
    )
    .unwrap();
    assert!(
        legacy
            .faces
            .values()
            .all(|f| f.corner_uvs.iter().all(|uv| *uv == [3e38, -3e38]))
    );
}
