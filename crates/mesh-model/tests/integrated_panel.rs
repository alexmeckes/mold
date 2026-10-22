use mesh_model::{integrated_panel::Params, *};

fn fixture() -> (PolyMesh, FaceId, FaceId) {
    let mut mesh = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box { size: [6., 4., 1.] }),
        )
        .unwrap(),
    )
    .unwrap();
    let top = select_faces_by_normal(&mesh, [0., 0., 1.], 0.999).unwrap()[0];
    let bottom = select_faces_by_normal(&mesh, [0., 0., -1.], 0.999).unwrap()[0];
    mesh.faces.get_mut(&top).unwrap().material = 7;
    let uv = mesh.faces[&top].corner_uvs.clone();
    mesh.game_attributes.uv1.insert(top, uv.clone());
    mesh.game_attributes.colors.insert(
        top,
        uv.iter()
            .map(|p| [p[0] * 0.25 + 0.1, p[1] * 0.25 + 0.1, 0.2, 1.])
            .collect(),
    );
    (mesh, top, bottom)
}
fn params(exit_face: FaceId) -> Params {
    Params {
        anchor: [0., 0., 0.5],
        tangent: [1., 0., 0.],
        profile: ProfileShape::Rectangle {
            center: [0., 0.],
            size: [3., 2.],
        },
        exit_face,
        recess_depth: 0.25,
        lip_width: 0.2,
        gap: 0.05,
        cover_thickness: 0.125,
        part_spacing: 2.,
        material: 2,
        gasket: Some(panel_seat::Gasket {
            width: 0.075,
            thickness: 0.03125,
            material: 3,
        }),
    }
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
fn part(mesh: &PolyMesh, plan: &OperationPlan, role: &str) -> PolyMesh {
    game::extract(mesh, &plan.output_roles[role], game::RegionCap::Open).unwrap()
}
#[test]
fn actual_body_recess_lip_aperture_and_independently_closed_matching_parts() {
    let (mesh, face, exit) = fixture();
    let original = mesh.clone();
    let p = params(exit);
    let planned = plan(
        &mesh,
        &Operation::IntegratedPanelSeat {
            face,
            params: p.clone(),
        },
    )
    .unwrap();
    let out = evaluate_reference(&planned).unwrap();
    assert_eq!(mesh, original);
    for (role, count) in [
        ("rim", 1),
        ("lip", 1),
        ("recess_walls", 4),
        ("aperture_walls", 4),
        ("exit_rim", 1),
        ("cover", 6),
        ("gasket", 16),
    ] {
        assert_eq!(planned.output_roles[role].len(), count, "{role}");
    }
    assert_eq!(out.faces[&face].hole_starts.len(), 1);
    assert_eq!(out.faces[&exit].hole_starts.len(), 1);
    let lip = planned.output_roles["lip"][0];
    assert_eq!(out.faces[&lip].hole_starts.len(), 1);
    assert!(
        out.faces[&lip]
            .vertices
            .iter()
            .all(|v| (out.vertices[v][2] - 0.25).abs() < 1e-6)
    );
    for role in ["body", "cover", "gasket"] {
        let component = part(&out, &planned, role);
        assert!(
            queries::evaluate(&component, &queries::Query::BoundaryLoops {})
                .unwrap()
                .boundary_loops
                .is_empty(),
            "{role}"
        );
        assert!(volume(&component) > 0., "{role}");
    }
    assert!(
        (volume(&part(&out, &planned, "body")) - (24. - 6. * 0.25 - 2.6 * 1.6 * 0.75)).abs() < 1e-5
    );
    assert!((volume(&part(&out, &planned, "cover")) - (2.9 * 1.9 * 0.125)).abs() < 1e-5);
    let bounds = |role: &str| {
        let q = part(&out, &planned, role);
        [
            q.vertices
                .values()
                .map(|p| p[2])
                .fold(f32::INFINITY, f32::min),
            q.vertices
                .values()
                .map(|p| p[2])
                .fold(f32::NEG_INFINITY, f32::max),
        ]
    };
    let cover = bounds("cover");
    let gasket = bounds("gasket");
    assert_eq!(cover, [2.28125, 2.40625]);
    assert_eq!(gasket, [4.25, 4.28125]);
    assert_eq!(cover[0] - p.part_spacing, gasket[1] - 2. * p.part_spacing);
    assert_eq!(gasket[0] - 2. * p.part_spacing, 0.25);
    for id in planned.output_roles["recess_walls"]
        .iter()
        .chain(&planned.output_roles["aperture_walls"])
        .chain(&planned.output_roles["lip"])
    {
        assert_eq!(out.faces[id].material, 2);
    }
    for id in planned.output_roles["cover"]
        .iter()
        .chain(&planned.output_roles["gasket"])
    {
        assert_eq!(planned.provenance[id], vec![face]);
        assert!(out.game_attributes.uv1.contains_key(id));
        assert!(out.game_attributes.colors.contains_key(id));
    }
    spatial::reject_intersections(&out).unwrap();
}
#[test]
fn invalid_fit_wall_exit_containment_and_precision_reject_without_source_changes() {
    let (mesh, face, exit) = fixture();
    let original = mesh.clone();
    for mutate in [
        |p: &mut Params| p.recess_depth = 1.,
        |p: &mut Params| p.gap = p.lip_width,
        |p: &mut Params| p.cover_thickness = 0.3,
        |p: &mut Params| p.gasket.as_mut().unwrap().width = 0.2,
        |p: &mut Params| p.part_spacing = 1.,
        |p: &mut Params| {
            p.profile = ProfileShape::Rectangle {
                center: [3., 0.],
                size: [3., 2.],
            }
        },
        |p: &mut Params| p.lip_width = p.gap.next_up(),
        |p: &mut Params| p.recess_depth = p.cover_thickness,
    ] {
        let mut p = params(exit);
        mutate(&mut p);
        assert!(plan(&mesh, &Operation::IntegratedPanelSeat { face, params: p }).is_err());
        assert_eq!(mesh, original);
    }
    let mut p = params(exit);
    p.exit_face = face;
    assert!(plan(&mesh, &Operation::IntegratedPanelSeat { face, params: p }).is_err());
    let mut p = params(exit);
    p.gasket = None;
    p.cover_thickness = p.recess_depth;
    let planned = plan(&mesh, &Operation::IntegratedPanelSeat { face, params: p }).unwrap();
    assert!(planned.output_roles["gasket"].is_empty());
}
#[test]
fn concave_and_rotated_supports_use_the_same_existing_body() {
    let (mut mesh, face, exit) = fixture();
    // An exact axis permutation demonstrates placement along a non-Z normal.
    for v in mesh.vertices.values_mut() {
        *v = [v[2], v[0], v[1]];
    }
    let mut p = params(exit);
    p.anchor = [0.5, 0., 0.];
    p.tangent = [0., 1., 0.];
    p.profile = ProfileShape::Polygon {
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
    };
    let planned = plan(&mesh, &Operation::IntegratedPanelSeat { face, params: p }).unwrap();
    let out = evaluate_reference(&planned).unwrap();
    assert_eq!(planned.output_roles["recess_walls"].len(), 8);
    assert!(
        planned.output_roles["lip"]
            .iter()
            .flat_map(|id| &out.faces[id].vertices)
            .all(|v| (out.vertices[v][0] - 0.25).abs() < 1e-6)
    );
    assert_eq!(planned.output_roles["rim"], vec![face]);
}

#[test]
fn existing_holes_and_unrelated_closed_component_attributes_survive() {
    let (mesh, face, exit) = fixture();
    let mesh = evaluate_reference(
        &plan(
            &mesh,
            &Operation::ProfilePocket {
                face,
                params: profile_pocket::Params {
                    anchor: [0., 0., 0.5],
                    tangent: [1., 0., 0.],
                    profile: ProfileShape::Rectangle {
                        center: [2.2, 0.],
                        size: [0.4, 0.4],
                    },
                    termination: profile_pocket::Termination::Through { exit_face: exit },
                    name: "old_hole".into(),
                },
            },
        )
        .unwrap(),
    )
    .unwrap();
    let existing = mesh
        .faces
        .keys()
        .copied()
        .collect::<std::collections::BTreeSet<_>>();
    let mut mesh = evaluate_reference(
        &plan(
            &mesh,
            &Operation::Game(game::GameOperation::Create {
                surface: game::Surface::SegmentedBox {
                    size: [1.; 3],
                    divisions: [1; 3],
                },
                origin: [10., 0., 0.],
                material: 19,
            }),
        )
        .unwrap(),
    )
    .unwrap();
    let others = mesh
        .faces
        .keys()
        .filter(|id| !existing.contains(id))
        .copied()
        .collect::<Vec<_>>();
    for id in &others {
        mesh.faces.get_mut(id).unwrap().material = 19;
        mesh.game_attributes.uv1.insert(*id, vec![[0.2, 0.3]; 4]);
        mesh.game_attributes
            .colors
            .insert(*id, vec![[0.2, 0.3, 0.7, 1.]; 4]);
    }
    let before = game::extract(&mesh, &others, game::RegionCap::Open).unwrap();
    let original_top = mesh.faces[&face].clone();
    let planned = plan(
        &mesh,
        &Operation::IntegratedPanelSeat {
            face,
            params: params(exit),
        },
    )
    .unwrap();
    let out = evaluate_reference(&planned).unwrap();
    assert_eq!(
        out.faces[&face].hole_names,
        vec!["old_hole", "panel_recess"]
    );
    assert_eq!(
        out.faces[&exit].hole_names,
        vec!["old_hole", "panel_aperture"]
    );
    assert_eq!(
        out.faces[&face].corner_uvs[..original_top.vertices.len()],
        original_top.corner_uvs
    );
    assert!(
        (volume(&part(&out, &planned, "body")) - (24. - 0.16 - 6. * 0.25 - 2.6 * 1.6 * 0.75)).abs()
            < 1e-5
    );
    let after = game::extract(&out, &others, game::RegionCap::Open).unwrap();
    assert_eq!(after.vertices, before.vertices);
    assert_eq!(after.faces, before.faces);
    assert_eq!(after.edges, before.edges);
    assert_eq!(after.game_attributes, before.game_attributes);
    assert!(
        others
            .iter()
            .all(|id| !planned.output_roles["body"].contains(id))
    );
}

#[test]
fn tilted_panel_preserves_spatial_affine_cap_charts_and_contact_planes() {
    let (mut mesh, face, exit) = fixture();
    let positions = mesh.faces[&face]
        .vertices
        .iter()
        .map(|id| mesh.vertices[id])
        .collect::<Vec<_>>();
    mesh.faces.get_mut(&face).unwrap().corner_uvs =
        positions.iter().map(|p| [p[0], p[1]]).collect();
    mesh.game_attributes
        .uv1
        .insert(face, positions.iter().map(|p| [p[0], p[1]]).collect());
    mesh.game_attributes.colors.insert(
        face,
        positions
            .iter()
            .map(|p| [p[0] * 0.1 + 0.5, p[1] * 0.1 + 0.5, 0.2, 1.])
            .collect(),
    );
    for v in mesh.vertices.values_mut() {
        let [x, y, z] = *v;
        *v = [0.6 * x + 0.8 * z, y, -0.8 * x + 0.6 * z];
    }
    let mut p = params(exit);
    p.anchor = [0.4, 0., 0.3];
    p.tangent = [0.6, 0., -0.8];
    let planned = plan(&mesh, &Operation::IntegratedPanelSeat { face, params: p }).unwrap();
    let out = evaluate_reference(&planned).unwrap();
    // Cover caps are the final two cover faces. UVs sample their actual inset
    // footprint instead of stretching the original mouth chart to the cover.
    for id in planned.output_roles["cover"].iter().rev().take(2) {
        let f = &out.faces[id];
        for (corner, v) in f.vertices.iter().enumerate() {
            let p = out.vertices[v];
            let x = 0.6 * f64::from(p[0]) - 0.8 * f64::from(p[2]);
            let uv = f.corner_uvs[corner];
            assert!((f64::from(uv[0]) - x).abs() < 2e-6);
            assert!((uv[1] - p[1]).abs() < 2e-6);
            let c = out.game_attributes.colors[id][corner];
            assert!((f64::from(c[0]) - (x * 0.1 + 0.5)).abs() < 2e-6);
        }
    }
    let cover_vertices = planned.output_roles["cover"]
        .iter()
        .flat_map(|id| out.faces[id].vertices.iter().copied())
        .collect::<std::collections::BTreeSet<_>>();
    assert!(
        out.edges
            .values()
            .filter(|e| e.vertices.iter().all(|v| cover_vertices.contains(v)))
            .all(|e| e.seam && e.crease == 1.)
    );
}

#[test]
fn through_aperture_joins_outer_and_inner_cavity_shells_in_body_role() {
    let make_box = |size| {
        evaluate_reference(
            &plan(
                &PolyMesh::default(),
                &Operation::Primitive(Primitive::Box { size }),
            )
            .unwrap(),
        )
        .unwrap()
    };
    let outer = make_box([6., 4., 3.]);
    let inner = make_box([5., 3., 2.]);
    let mesh = evaluate_reference(
        &plan(
            &outer,
            &Operation::BooleanSolid {
                kind: BooleanKind::Difference,
                operand: Box::new(inner),
                operand_roles: Default::default(),
            },
        )
        .unwrap(),
    )
    .unwrap();
    let plane_face = |z: f32| {
        *mesh
            .faces
            .iter()
            .find(|(_, f)| f.vertices.iter().all(|id| mesh.vertices[id][2] == z))
            .unwrap()
            .0
    };
    let face = plane_face(1.5);
    let exit = plane_face(1.);
    let mut p = params(exit);
    p.anchor = [0., 0., 1.5];
    let planned = plan(&mesh, &Operation::IntegratedPanelSeat { face, params: p }).unwrap();
    let out = evaluate_reference(&planned).unwrap();
    assert!(planned.output_roles["body"].contains(&exit));
    assert_eq!(
        planned.output_roles["body"].len()
            + planned.output_roles["cover"].len()
            + planned.output_roles["gasket"].len(),
        out.faces.len()
    );
    let body = part(&out, &planned, "body");
    assert!(
        queries::evaluate(&body, &queries::Query::BoundaryLoops {})
            .unwrap()
            .boundary_loops
            .is_empty()
    );
    assert!((volume(&body) - (72. - 30. - 6. * 0.25 - 2.6 * 1.6 * 0.25)).abs() < 1e-5);
}
