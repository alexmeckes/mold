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
fn authored() -> PolyMesh {
    let mut m = cube();
    for (&id, f) in &m.faces {
        m.game_attributes.uv1.insert(
            id,
            (0..f.vertices.len())
                .map(|i| [i as f32, id.0 as f32])
                .collect(),
        );
        m.game_attributes.colors.insert(
            id,
            (0..f.vertices.len())
                .map(|i| [i as f32 / 4., 0.2, 0.4, 1.])
                .collect(),
        );
    }
    m
}
#[test]
fn extrusion_duplicates_boundary_corners_without_merging_charts() {
    let m = authored();
    let id = *m.faces.keys().next().unwrap();
    let n = {
        let f = &m.faces[&id];
        let a = m.vertices[&f.vertices[0]];
        let b = m.vertices[&f.vertices[1]];
        let c = m.vertices[&f.vertices[2]];
        let u = std::array::from_fn::<_, 3, _>(|i| b[i] - a[i]);
        let v = std::array::from_fn::<_, 3, _>(|i| c[i] - a[i]);
        [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ]
    };
    let p = plan(
        &m,
        &Operation::Extrude {
            faces: vec![id],
            offset: n,
        },
    )
    .unwrap();
    let out = evaluate_reference(&p).unwrap();
    assert_eq!(out.game_attributes.uv1[&id], m.game_attributes.uv1[&id]);
    for (&f, parents) in &p.provenance {
        if !m.faces.contains_key(&f) {
            let a = &out.game_attributes.uv1[&f];
            assert_eq!(parents, &vec![id]);
            assert_eq!(a[0], a[3]);
            assert_eq!(a[1], a[2]);
        }
    }
    assert_eq!(out.game_attributes.uv1.len(), out.faces.len());
}
#[test]
fn subdivision_interpolates_each_chart_independently() {
    let m = authored();
    let p = plan(
        &m,
        &Operation::Subdivide {
            faces: m.faces.keys().copied().collect(),
        },
    )
    .unwrap();
    let out = evaluate_reference(&p).unwrap();
    assert_eq!(out.game_attributes.uv1.len(), 24);
    for (&id, parents) in &p.provenance {
        let parent = parents[0];
        let uv = &out.game_attributes.uv1[&id];
        assert_eq!(uv[2], [1.5, parent.0 as f32]);
        assert_eq!(out.faces[&id].material, m.faces[&parent].material);
    }
}
#[test]
fn bevel_rejects_ambiguous_charts_atomically_and_accepts_shared_constant() {
    let mut m = authored();
    let edge = *m.edges.keys().next().unwrap();
    let before = m.clone();
    assert!(plan(&m, &Operation::Bevel { edge, width: 0.1 }).is_err());
    assert_eq!(m, before);
    for v in m.game_attributes.uv1.values_mut() {
        v.fill([0.25, 0.75]);
    }
    for v in m.game_attributes.colors.values_mut() {
        v.fill([0.2, 0.3, 0.4, 1.]);
    }
    let chamfer = evaluate_reference(
        &plan(
            &m,
            &Operation::ChamferNetwork {
                edges: vec![edge],
                width: 0.1,
            },
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(chamfer.game_attributes.colors.len(), chamfer.faces.len());
    let out =
        evaluate_reference(&plan(&m, &Operation::Bevel { edge, width: 0.1 }).unwrap()).unwrap();
    assert_eq!(out.game_attributes.colors.len(), out.faces.len());
    assert!(
        out.game_attributes
            .uv1
            .values()
            .flatten()
            .all(|v| *v == [0.25, 0.75])
    );
}
#[test]
fn boolean_transfers_both_origins_and_rejects_nonconstant_without_mutation() {
    let mut a = cube();
    let mut b = cube();
    for p in b.vertices.values_mut() {
        p[0] += 1.;
    }
    for (&id, f) in &a.faces {
        a.game_attributes
            .uv1
            .insert(id, vec![[0.1, 0.2]; f.vertices.len()]);
        a.game_attributes
            .colors
            .insert(id, vec![[1., 0., 0., 1.]; f.vertices.len()]);
    }
    for (&id, f) in &mut b.faces {
        f.material = 7;
        b.game_attributes
            .uv1
            .insert(id, vec![[0.8, 0.9]; f.vertices.len()]);
        b.game_attributes
            .colors
            .insert(id, vec![[0., 1., 0., 1.]; f.vertices.len()]);
    }
    let op = Operation::Boolean {
        kind: BooleanKind::Difference,
        operand: Box::new(b.clone()),
    };
    let out = evaluate_reference(&plan(&a, &op).unwrap()).unwrap();
    assert_eq!(out.game_attributes.colors.len(), out.faces.len());
    assert!(out.faces.values().any(|f| f.material == 7));
    for (&id, f) in &out.faces {
        assert_eq!(
            out.game_attributes.colors[&id][0],
            if f.material == 7 {
                [0., 1., 0., 1.]
            } else {
                [1., 0., 0., 1.]
            }
        );
    }
    for values in b.game_attributes.uv1.values_mut() {
        values[0] = [0.3, 0.4];
    }
    let before = a.clone();
    assert!(
        plan(
            &a,
            &Operation::Boolean {
                kind: BooleanKind::Union,
                operand: Box::new(b)
            }
        )
        .is_err()
    );
    assert_eq!(a, before);
}
#[test]
fn boolean_rejects_nonconstant_surviving_source_chart_and_invalid_operand_channels() {
    let mut a = authored();
    let mut b = cube();
    for p in b.vertices.values_mut() {
        p[0] += 1.;
    }
    let before = a.clone();
    assert!(
        plan(
            &a,
            &Operation::Boolean {
                kind: BooleanKind::Difference,
                operand: Box::new(b.clone())
            }
        )
        .is_err()
    );
    assert_eq!(a, before);
    a.game_attributes = game::Attributes::default();
    let face = *b.faces.keys().next().unwrap();
    b.game_attributes
        .colors
        .insert(face, vec![[1., 0., 0., 1.]]);
    assert!(
        plan(
            &a,
            &Operation::Boolean {
                kind: BooleanKind::Union,
                operand: Box::new(b)
            }
        )
        .is_err()
    );
    assert!(a.game_attributes.is_empty());
}
