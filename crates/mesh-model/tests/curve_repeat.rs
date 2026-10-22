use mesh_model::curve_repeat::*;
use mesh_model::*;
fn cube() -> PolyMesh {
    evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box { size: [0.2; 3] }),
        )
        .unwrap(),
    )
    .unwrap()
}
fn params() -> CurveRepeatParams {
    CurveRepeatParams {
        path: vec![[0., 0., 0.], [3., 0., 0.], [3., 4., 0.]],
        distribution: CurveDistribution::Count { count: 3 },
        start_margin: 0.,
        end_margin: 0.,
        anchor: [0.; 3],
        source_forward: [1., 0., 0.],
        source_up: [0., 0., 1.],
        orientation: CurveOrientation::Fixed,
        keep_original: false,
    }
}
fn operation(m: &PolyMesh, p: CurveRepeatParams) -> Operation {
    Operation::CurveRepeat {
        faces: m.faces.keys().copied().collect(),
        params: p,
    }
}
fn center(m: &PolyMesh, faces: &[FaceId]) -> [f32; 3] {
    let ids = faces
        .iter()
        .flat_map(|f| m.faces[f].vertices.iter().copied())
        .collect::<std::collections::BTreeSet<_>>();
    std::array::from_fn(|i| ids.iter().map(|v| m.vertices[v][i]).sum::<f32>() / ids.len() as f32)
}
#[test]
fn count_uses_sampled_arclength_and_copies_attributes() {
    let mut m = cube();
    for (id, f) in &mut m.faces {
        f.material = 7;
        f.shading = FaceShading::Smooth;
        m.game_attributes
            .uv1
            .insert(*id, vec![[0.25, 0.75]; f.vertices.len()]);
        m.game_attributes
            .colors
            .insert(*id, vec![[0.2, 0.4, 0.6, 1.]; f.vertices.len()]);
    }
    for e in m.edges.values_mut() {
        e.seam = true;
        e.crease = 0.75;
    }
    let before = m.clone();
    let p = plan(&m, &operation(&m, params())).unwrap();
    let out = evaluate_reference(&p).unwrap();
    assert_eq!(m, before);
    assert_eq!(out.faces.len(), 18);
    for (i, expected) in [[0., 0., 0.], [3., 0.5, 0.], [3., 4., 0.]]
        .iter()
        .enumerate()
    {
        let c = center(&out, &p.output_roles[&format!("instance_{}", i + 1)]);
        for k in 0..3 {
            assert!((c[k] - expected[k]).abs() < 1e-5);
        }
    }
    for (id, f) in &out.faces {
        assert_eq!(f.material, 7);
        assert_eq!(f.shading, FaceShading::Smooth);
        assert_eq!(out.game_attributes.uv1[id], vec![[0.25, 0.75]; 4]);
        assert_eq!(out.game_attributes.colors[id], vec![[0.2, 0.4, 0.6, 1.]; 4]);
        assert_eq!(p.provenance[id].len(), 1);
    }
    assert!(out.edges.values().all(|e| e.seam && e.crease == 0.75));
}
#[test]
fn transported_tangent_and_twist_map_source_axes() {
    let m = cube();
    let mut settings = params();
    settings.distribution = CurveDistribution::Count { count: 1 };
    settings.start_margin = 4.;
    settings.orientation = CurveOrientation::Transported {
        up: [0., 0., 1.],
        twist_degrees: 90.,
    };
    let p = plan(&m, &operation(&m, settings)).unwrap();
    let out = evaluate_reference(&p).unwrap();
    let recipe = &p.positions[0];
    let source = m.vertices[&recipe.terms[0].source];
    let actual = out.vertices[&recipe.vertex];
    // forward +X becomes +Y; up +Z rolls to right -X; source +Y becomes -Z.
    let expected = [3. - source[2], 1. + source[0], -source[1]];
    for i in 0..3 {
        assert!((actual[i] - expected[i]).abs() < 1e-5);
    }
}
#[test]
fn spacing_margins_anchor_and_retained_source() {
    let m = cube();
    let mut settings = params();
    settings.path = vec![[5., 0., 0.], [15., 0., 0.]];
    settings.distribution = CurveDistribution::Spacing { spacing: 3. };
    settings.start_margin = 1.;
    settings.end_margin = 2.;
    settings.anchor = [1., 0., 0.];
    settings.keep_original = true;
    let p = plan(&m, &operation(&m, settings)).unwrap();
    let out = evaluate_reference(&p).unwrap();
    assert_eq!(out.faces.len(), 24);
    for (id, f) in &m.faces {
        assert_eq!(&out.faces[id], f);
    }
    for (id, v) in &m.vertices {
        assert_eq!(&out.vertices[id], v);
    }
    for (i, x) in [5., 8., 11.].iter().enumerate() {
        assert!(
            (center(&out, &p.output_roles[&format!("instance_{}", i + 1)])[0] - x).abs() < 1e-5
        );
    }
}
#[test]
fn invalid_paths_counts_frames_contacts_are_atomic() {
    let m = cube();
    let before = m.clone();
    let mut cases = vec![];
    let mut p = params();
    p.path[1] = p.path[0];
    cases.push(p);
    let mut p = params();
    p.distribution = CurveDistribution::Count { count: 17 };
    cases.push(p);
    let mut p = params();
    p.source_up = p.source_forward;
    cases.push(p);
    let mut p = params();
    p.start_margin = 9.;
    cases.push(p);
    let mut p = params();
    p.path = vec![[0.; 3], [0.2, 0., 0.]];
    p.distribution = CurveDistribution::Count { count: 2 };
    cases.push(p);
    let mut p = params();
    p.keep_original = true;
    cases.push(p);
    let mut p = params();
    p.path = vec![[0.; 3], [3., 0., 0.], [0.; 3]];
    p.orientation = CurveOrientation::Transported {
        up: [0., 0., 1.],
        twist_degrees: 0.,
    };
    cases.push(p);
    for p in cases {
        assert!(plan(&m, &operation(&m, p)).is_err());
        assert_eq!(m, before);
    }
}
#[test]
fn unrelated_component_stays_identical_and_partial_selection_rejects() {
    let original = cube();
    let source_faces = original.faces.keys().copied().collect::<Vec<_>>();
    let m = evaluate_reference(
        &plan(
            &original,
            &Operation::LinearArray {
                faces: source_faces.clone(),
                offset: [20., 0., 0.],
                count: 2,
            },
        )
        .unwrap(),
    )
    .unwrap();
    let p = plan(
        &m,
        &Operation::CurveRepeat {
            faces: source_faces.clone(),
            params: params(),
        },
    )
    .unwrap();
    let out = evaluate_reference(&p).unwrap();
    for (id, face) in &m.faces {
        if !source_faces.contains(id) {
            assert_eq!(&out.faces[id], face);
            for v in &face.vertices {
                assert_eq!(out.vertices[v], m.vertices[v]);
            }
        }
    }
    assert!(
        plan(
            &m,
            &Operation::CurveRepeat {
                faces: vec![source_faces[0]],
                params: params()
            }
        )
        .is_err()
    );
}
#[test]
fn sampled_curved_armor_border_places_fasteners_on_samples() {
    let m = cube();
    let mut settings = params();
    settings.path = (0..=4)
        .map(|i| {
            let a = i as f32 * std::f32::consts::FRAC_PI_2 / 4.;
            [5. * a.cos(), 5. * a.sin(), 0.]
        })
        .collect();
    settings.distribution = CurveDistribution::Count { count: 5 };
    settings.orientation = CurveOrientation::Transported {
        up: [0., 0., 1.],
        twist_degrees: 0.,
    };
    let expected = settings.path.clone();
    let p = plan(&m, &operation(&m, settings)).unwrap();
    let out = evaluate_reference(&p).unwrap();
    for (i, position) in expected.iter().enumerate() {
        let actual = center(&out, &p.output_roles[&format!("instance_{}", i + 1)]);
        for k in 0..3 {
            assert!((actual[k] - position[k]).abs() < 1e-5);
        }
    }
}
