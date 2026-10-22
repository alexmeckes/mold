use mesh_model::{panel_seat::*, *};
fn fixture() -> (PolyMesh, FaceId) {
    let mut m = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Profile {
                profile: Profile {
                    outer: ProfileShape::Polygon {
                        points: vec![
                            [-1.5, -1.],
                            [1.5, -1.],
                            [1.5, 1.],
                            [0.4, 1.],
                            [0.4, 0.5],
                            [-0.4, 0.5],
                            [-0.4, 1.],
                            [-1.5, 1.],
                        ],
                    },
                    holes: vec![],
                },
            }),
        )
        .unwrap(),
    )
    .unwrap();
    let f = *m.faces.keys().next().unwrap();
    m.faces.get_mut(&f).unwrap().material = 7;
    m.game_attributes
        .uv1
        .insert(f, (0..8).map(|i| [i as f32 / 8., 0.3]).collect());
    m.game_attributes
        .colors
        .insert(f, (0..8).map(|i| [i as f32 / 8., 0.2, 0.5, 1.]).collect());
    for edge in m.edges.values_mut() {
        edge.crease = 0.4;
    }
    (m, f)
}
fn params() -> Params {
    Params {
        gap: 0.04,
        recess_depth: 0.2,
        lip_width: 0.18,
        wall_width: 0.14,
        seat_thickness: 0.12,
        cover_thickness: 0.12,
        part_spacing: 2.,
        material: 2,
        gasket: Some(Gasket {
            width: 0.09,
            thickness: 0.03,
            material: 3,
        }),
    }
}
#[test]
fn concave_seat_has_actual_recess_support_matching_cover_and_closed_parts() {
    let (m, f) = fixture();
    let original = m.clone();
    let p = params();
    let plan = plan(
        &m,
        &Operation::PanelSeat {
            face: f,
            params: p.clone(),
        },
    )
    .unwrap();
    let out = evaluate_reference(&plan).unwrap();
    assert_eq!(m, original);
    assert_eq!(plan.output_roles["lip"].len(), 8);
    for id in &plan.output_roles["lip"] {
        assert!(plan.output_roles["seat"].contains(id));
        for v in &out.faces[id].vertices {
            assert!((out.vertices[v][2] + 0.2).abs() < 1e-6);
        }
    }
    for role in ["seat", "cover", "gasket"] {
        let part = game::extract(&out, &plan.output_roles[role], game::RegionCap::Open).unwrap();
        assert!(
            queries::evaluate(&part, &queries::Query::BoundaryLoops {})
                .unwrap()
                .boundary_loops
                .is_empty()
        );
    }
    spatial::reject_intersections(&out).unwrap();
    let zs = |role: &str| {
        let q = plan.output_roles[role]
            .iter()
            .flat_map(|id| out.faces[id].vertices.iter())
            .map(|v| out.vertices[v][2]);
        [
            q.clone().fold(f32::INFINITY, f32::min),
            q.fold(f32::NEG_INFINITY, f32::max),
        ]
    };
    assert_eq!(zs("seat"), [-0.32, 0.]);
    let cover = zs("cover");
    let gasket = zs("gasket");
    assert!((cover[0] - 2. + 0.17).abs() < 1e-6);
    assert!((cover[1] - 2. + 0.05).abs() < 1e-6);
    assert!((gasket[1] - 4. - (cover[0] - 2.)).abs() < 1e-6);
    // Top and bottom cap source charts have corresponding original corners.
    let caps = plan.output_roles["cover"]
        .iter()
        .filter(|id| out.faces[id].vertices.len() == 8)
        .collect::<Vec<_>>();
    assert_eq!(caps.len(), 2);
    assert_eq!(out.faces[caps[0]].corner_uvs, m.faces[&f].corner_uvs);
    assert_eq!(out.game_attributes.uv1[caps[0]], m.game_attributes.uv1[&f]);
    assert_eq!(
        out.game_attributes.colors[caps[1]],
        m.game_attributes.colors[&f]
            .iter()
            .copied()
            .rev()
            .collect::<Vec<_>>()
    );
    for id in &plan.output_roles["faces"] {
        assert_eq!(plan.provenance[id], vec![f]);
        assert!(out.game_attributes.colors.contains_key(id));
        assert!(out.game_attributes.uv1.contains_key(id));
    }
    assert!(out.edges.values().all(|e| e.seam));
    assert_eq!(
        out.edges.values().filter(|e| e.crease == 0.4).count(),
        8 * 12
    );
}
#[test]
fn invalid_fit_offsets_precision_and_other_components_are_atomic() {
    let (m, f) = fixture();
    for mutate in [
        |p: &mut Params| p.gap = p.lip_width,
        |p: &mut Params| p.cover_thickness = 0.3,
        |p: &mut Params| p.gasket.as_mut().unwrap().width = 0.2,
        |p: &mut Params| p.part_spacing = 0.1,
        |p: &mut Params| p.lip_width = 1.,
    ] {
        let mut p = params();
        mutate(&mut p);
        assert!(plan(&m, &Operation::PanelSeat { face: f, params: p }).is_err());
    }
    let mut far = m.clone();
    for v in far.vertices.values_mut() {
        v[0] += 1_000_000.;
    }
    assert!(
        plan(
            &far,
            &Operation::PanelSeat {
                face: f,
                params: params()
            }
        )
        .is_err()
    );
    let mut p = params();
    p.gasket = None;
    let plan = plan(&m, &Operation::PanelSeat { face: f, params: p }).unwrap();
    assert!(plan.output_roles["gasket"].is_empty());
    assert_eq!(m, fixture().0);
}

#[test]
fn tiny_residual_support_and_recess_reject_but_exact_flush_is_supported() {
    let (m, f) = fixture();
    let mut p = params();
    p.gasket = None;
    p.lip_width = p.gap.next_up();
    assert!(plan(&m, &Operation::PanelSeat { face: f, params: p }).is_err());
    let mut p = params();
    p.gasket.as_mut().unwrap().width = (p.lip_width - p.gap).next_down();
    assert!(plan(&m, &Operation::PanelSeat { face: f, params: p }).is_err());
    let mut p = params();
    p.cover_thickness = 0.125;
    p.gasket.as_mut().unwrap().thickness = 0.03125;
    p.recess_depth = 0.15625;
    plan(
        &m,
        &Operation::PanelSeat {
            face: f,
            params: p.clone(),
        },
    )
    .unwrap();
    p.recess_depth = p.recess_depth.next_up();
    let e = plan(&m, &Operation::PanelSeat { face: f, params: p })
        .unwrap_err()
        .to_string();
    assert!(e.contains("top recess audit"), "{e}");
}
#[test]
fn unrelated_component_attributes_and_ids_survive() {
    let (mut m, face) = fixture();
    m = evaluate_reference(
        &plan(
            &m,
            &Operation::Game(game::GameOperation::Create {
                surface: game::Surface::Grid {
                    size: [1.; 2],
                    divisions: [1; 2],
                },
                origin: [8., 0., 0.],
                material: 9,
            }),
        )
        .unwrap(),
    )
    .unwrap();
    let other = *m.faces.keys().last().unwrap();
    m.game_attributes.uv1.insert(other, vec![[0.2, 0.7]; 4]);
    m.game_attributes
        .colors
        .insert(other, vec![[0.1, 0.3, 0.9, 1.]; 4]);
    let unchanged = game::extract(&m, &[other], game::RegionCap::Open).unwrap();
    let planned = plan(
        &m,
        &Operation::PanelSeat {
            face,
            params: params(),
        },
    )
    .unwrap();
    let out = evaluate_reference(&planned).unwrap();
    let actual = game::extract(&out, &[other], game::RegionCap::Open).unwrap();
    assert_eq!(actual.vertices, unchanged.vertices);
    assert_eq!(actual.edges, unchanged.edges);
    assert_eq!(actual.faces, unchanged.faces);
    assert_eq!(actual.game_attributes, unchanged.game_attributes);
}
