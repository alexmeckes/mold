use mesh_model::character_shape::*;
use mesh_model::*;

fn import(text: &str) -> PolyMesh {
    obj::import_obj(text, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh
}
fn sheet() -> PolyMesh {
    import(
        "v 0 0 0\nv 1 0 0\nv 2 0 0\nv 0 1 0\nv 1 1 0\nv 2 1 0\nf 1 2 5\nf 1 5 4\nf 2 3 6\nf 2 6 5\n",
    )
}
fn octahedron() -> PolyMesh {
    import(
        "v 1 0 0\nv 0 1 0\nv -1 0 0\nv 0 -1 0\nv 0 0 2\nv 0 0 -1\nf 1 2 5\nf 2 3 5\nf 3 4 5\nf 4 1 5\nf 2 1 6\nf 3 2 6\nf 4 3 6\nf 1 4 6\n",
    )
}
fn all(mesh: &PolyMesh) -> Vec<VertexId> {
    mesh.vertices.keys().copied().collect()
}
fn at(mesh: &PolyMesh, point: [f32; 3]) -> VertexId {
    *mesh.vertices.iter().find(|(_, p)| **p == point).unwrap().0
}
fn translated(radius: f32, offset: [f32; 3]) -> CharacterShapeParams {
    CharacterShapeParams::MaskedTransform {
        center: [0.; 3],
        matrix: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
        offset,
        radius,
        falloff: Falloff::Linear,
        symmetry: None,
    }
}
fn apply(
    mesh: &PolyMesh,
    seeds: &[VertexId],
    pins: &[VertexId],
    masks: &[VertexMaskGroup],
    params: &CharacterShapeParams,
) -> PolyMesh {
    evaluate_reference(&build(mesh, &all(mesh), seeds, pins, masks, params).unwrap()).unwrap()
}
fn fields_unchanged(a: &PolyMesh, b: &PolyMesh) {
    assert_eq!(a.faces, b.faces);
    assert_eq!(a.edges, b.edges);
    assert_eq!(a.game_attributes, b.game_attributes);
    assert_eq!(a.next_id, b.next_id);
}
fn signed_volume(mesh: &PolyMesh) -> f64 {
    // Independent determinant evaluation on the fixture's authored triangles.
    mesh.faces
        .values()
        .map(|f| {
            assert_eq!(f.vertices.len(), 3);
            let [a, b, c] =
                std::array::from_fn::<_, 3, _>(|i| mesh.vertices[&f.vertices[i]].map(f64::from));
            (a[0] * (b[1] * c[2] - b[2] * c[1])
                + a[1] * (b[2] * c[0] - b[0] * c[2])
                + a[2] * (b[0] * c[1] - b[1] * c[0]))
                / 6.
        })
        .sum()
}
#[test]
fn edge_distance_falloff_has_independent_weights_and_no_disconnected_leak() {
    let mesh =
        import("v 0 0 0\nv 1 0 0\nv 0 1 0\nv 0 0 0.01\nv 1 0 0.01\nv 0 1 0.01\nf 1 2 3\nf 4 5 6\n");
    let seed = at(&mesh, [0.; 3]);
    for falloff in [
        Falloff::Linear,
        Falloff::Smooth,
        Falloff::Sharp,
        Falloff::Constant,
    ] {
        let weights = soft_selection_weights(&mesh, &all(&mesh), &[seed], 2., falloff).unwrap();
        assert_eq!(weights[&seed], 1.);
        let expected = match falloff {
            Falloff::Linear | Falloff::Smooth => 0.5,
            Falloff::Sharp => 0.25,
            Falloff::Constant => 1.,
        };
        assert_eq!(weights[&at(&mesh, [1., 0., 0.])], expected);
        assert_eq!(weights[&at(&mesh, [0., 0., 0.01])], 0.);
    }
    let output = apply(&mesh, &[seed], &[], &[], &translated(2., [0., 0., 0.1]));
    for (&v, p) in &mesh.vertices {
        if p[2] == 0.01 {
            assert_eq!(output.vertices[&v], *p);
        }
    }
}
#[test]
fn graph_distance_follows_edges_instead_of_crossing_a_face_diagonal() {
    let mesh = import("v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nf 1 2 3 4\n");
    let seed = at(&mesh, [0.; 3]);
    let weights =
        soft_selection_weights(&mesh, &all(&mesh), &[seed], 1.5, Falloff::Linear).unwrap();
    assert_eq!(weights[&at(&mesh, [1., 1., 0.])], 0.);
    assert!((weights[&at(&mesh, [1., 0., 0.])] - 1. / 3.).abs() < 1e-7);
}
#[test]
fn masked_centered_transform_preserves_pins_attributes_and_named_roles() {
    let mut mesh = sheet();
    for (&id, f) in &mut mesh.faces {
        f.shading = FaceShading::Smooth;
        f.material = 7;
        mesh.game_attributes.uv1.insert(id, f.corner_uvs.clone());
        mesh.game_attributes
            .colors
            .insert(id, vec![[0.2, 0.4, 0.6, 1.]; 3]);
    }
    for edge in mesh.edges.values_mut() {
        edge.crease = 0.375;
        edge.seam = true;
    }
    let before = mesh.clone();
    let seed = at(&mesh, [0.; 3]);
    let pin = at(&mesh, [1., 0., 0.]);
    let half = at(&mesh, [0., 1., 0.]);
    let plan = build(
        &mesh,
        &all(&mesh),
        &[seed],
        &[pin],
        &[VertexMaskGroup {
            vertices: vec![half],
            weight: 0.5,
        }],
        &translated(2., [0., 0., 0.2]),
    )
    .unwrap();
    let output = evaluate_reference(&plan).unwrap();
    assert_eq!(output.vertices[&seed], [0., 0., 0.2]);
    assert_eq!(output.vertices[&pin], mesh.vertices[&pin]);
    assert_eq!(output.vertices[&half], [0., 1., 0.05]);
    assert_eq!(plan.vertex_roles["pinned"], vec![pin]);
    assert_eq!(plan.output_roles["faces"].len(), 4);
    fields_unchanged(&mesh, &output);
    assert_eq!(mesh, before);
    let mut params = translated(10., [0.; 3]);
    if let CharacterShapeParams::MaskedTransform {
        center,
        matrix,
        falloff,
        ..
    } = &mut params
    {
        *center = [1., 0., 0.];
        *matrix = [[2., 0., 0.], [0., 1., 0.], [0., 0., 1.]];
        *falloff = Falloff::Constant;
    }
    let out = apply(&mesh, &[seed], &[], &[], &params);
    assert_eq!(out.vertices[&seed], [-1., 0., 0.]);
    assert_eq!(out.vertices[&pin], [1., 0., 0.]);
}
#[test]
fn volume_relaxation_changes_irregular_shape_and_preserves_volume_and_landmark() {
    let mesh = octahedron();
    let pin = at(&mesh, [0., 0., 2.]);
    let params = CharacterShapeParams::VolumeRelax {
        iterations: 4,
        strength: 0.15,
        symmetry: None,
    };
    let output = apply(&mesh, &[], &[pin], &[], &params);
    assert_eq!(output.vertices[&pin], mesh.vertices[&pin]);
    assert_ne!(mesh.vertices, output.vertices);
    assert!((signed_volume(&mesh) - 2.).abs() < 1e-12);
    assert!((signed_volume(&output) - 2.).abs() < 4e-6);
    fields_unchanged(&mesh, &output);
}
#[test]
fn volume_relaxation_rejects_open_and_incomplete_components_without_mutation() {
    let params = CharacterShapeParams::VolumeRelax {
        iterations: 1,
        strength: 0.1,
        symmetry: None,
    };
    let open = sheet();
    assert!(
        build(&open, &all(&open), &[], &[], &[], &params)
            .unwrap_err()
            .to_string()
            .contains("closed")
    );
    let closed = octahedron();
    let before = closed.clone();
    assert!(
        build(&closed, &all(&closed)[1..], &[], &[], &[], &params)
            .unwrap_err()
            .to_string()
            .contains("complete")
    );
    assert_eq!(closed, before);
}
fn x_symmetry() -> SymmetryConstraint {
    SymmetryConstraint {
        plane: SymmetryPlane {
            origin: [0.; 3],
            normal: [1., 0., 0.],
        },
        tolerance: 0.02,
    }
}
#[test]
fn reusable_symmetry_pairs_and_edit_constraint_enforce_mirrored_results() {
    let mesh = octahedron();
    let symmetry = x_symmetry();
    let pairs = symmetry_mapping(&mesh, &all(&mesh), symmetry.plane, symmetry.tolerance).unwrap();
    let left = at(&mesh, [-1., 0., 0.]);
    let right = at(&mesh, [1., 0., 0.]);
    assert_eq!(pairs[&left], right);
    assert_eq!(pairs[&right], left);
    let mut params = translated(0.5, [-0.1, 0., 0.2]);
    if let CharacterShapeParams::MaskedTransform { symmetry: s, .. } = &mut params {
        *s = Some(symmetry);
    }
    let output = apply(&mesh, &[left], &[], &[], &params);
    assert_eq!(output.vertices[&left], [-1.1, 0., 0.2]);
    assert_eq!(output.vertices[&right], [1.1, 0., 0.2]);
    for (&a, &b) in &pairs {
        let p = output.vertices[&a];
        let q = output.vertices[&b];
        assert_eq!(p, [-q[0], q[1], q[2]]);
    }
    assert!(build(&mesh, &all(&mesh), &[left], &[left], &[], &params).is_err());
}
#[test]
fn constrained_sculpt_uses_full_one_sided_strength_and_overlap_is_not_doubled() {
    let mesh = octahedron();
    let left = at(&mesh, [-1., 0., 0.]);
    let right = at(&mesh, [1., 0., 0.]);
    let symmetry = Some(x_symmetry());
    for (radius, expected) in [(0.5, [-1.1, 0., 0.05]), (10., [-1., 0., 0.05])] {
        let params = CharacterShapeParams::Sculpt {
            symmetry,
            strokes: vec![SculptStroke {
                seed_index: 0,
                radius,
                strength: 0.5,
                falloff: Falloff::Constant,
                brush: SculptBrush::Grab {
                    offset: [-0.2, 0., 0.1],
                },
            }],
        };
        let output = apply(&mesh, &[left], &[], &[], &params);
        assert_eq!(output.vertices[&left], expected);
        assert_eq!(
            output.vertices[&right],
            [-expected[0], expected[1], expected[2]]
        );
    }
    let mut params = translated(10., [-0.1, 0., 0.2]);
    if let CharacterShapeParams::MaskedTransform {
        symmetry: s,
        falloff,
        ..
    } = &mut params
    {
        *s = symmetry;
        *falloff = Falloff::Constant;
    }
    let output = apply(&mesh, &[left, right], &[], &[], &params);
    assert_eq!(output.vertices[&left], [-1., 0., 0.2]);
    assert_eq!(output.vertices[&right], [1., 0., 0.2]);
    let masks = [VertexMaskGroup {
        vertices: vec![left, right],
        weight: 0.5,
    }];
    let output = apply(&mesh, &[left, right], &[], &masks, &params);
    assert_eq!(output.vertices[&left], [-1., 0., 0.1]);
    assert_eq!(output.vertices[&right], [1., 0., 0.1]);
    let output = apply(&mesh, &[left, right], &[left, right], &[], &params);
    assert_eq!(output.vertices[&left], mesh.vertices[&left]);
    assert_eq!(output.vertices[&right], mesh.vertices[&right]);
}
#[test]
fn volume_relaxation_retains_ordinary_polygon_planarity_and_accepts_explicit_quad_diagonals() {
    let mut mesh = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box { size: [2.; 3] }),
        )
        .unwrap(),
    )
    .unwrap();
    let params = CharacterShapeParams::VolumeRelax {
        iterations: 2,
        strength: 0.2,
        symmetry: None,
    };
    let result = build(&mesh, &all(&mesh), &[], &[], &[], &params)
        .unwrap_err()
        .to_string();
    assert!(result.contains("planar"), "{result}");
    for face in mesh.faces.values_mut() {
        face.quad_diagonal = Some(QuadDiagonal::ZeroTwo);
    }
    let result = build(&mesh, &all(&mesh), &[], &[], &[], &params);
    assert!(result.is_ok(), "{result:?}");
}

#[test]
fn smooth_brush_tail_quantization_is_feature_bounded_reported_and_wholly_ineffective_edits_reject()
{
    let mut mesh = sheet();
    for p in mesh.vertices.values_mut() {
        p[0] += 1024.;
    }
    let seed = at(&mesh, [1024., 0., 0.]);
    let tail = at(&mesh, [1025., 0., 0.]);
    let radius = 1.0001f32;
    let params = CharacterShapeParams::Sculpt {
        symmetry: None,
        strokes: vec![SculptStroke {
            seed_index: 0,
            radius,
            strength: 1.,
            falloff: Falloff::Smooth,
            brush: SculptBrush::Grab {
                offset: [0.125, 0., 0.],
            },
        }],
    };
    let plan = build(&mesh, &all(&mesh), &[seed], &[], &[], &params).unwrap();
    let output = evaluate_reference(&plan).unwrap();
    assert_eq!(output.vertices[&seed], [1024.125, 0., 0.]);
    assert_eq!(output.vertices[&tail], mesh.vertices[&tail]);
    assert!(plan.vertex_roles["quantized"].contains(&tail));
    assert!(!plan.vertex_roles["moved"].contains(&tail));
    let t = 1. - 1. / f64::from(radius);
    let expected_tail_motion = 0.125 * t * t * (3. - 2. * t);
    assert!(expected_tail_motion > 0.);
    // Every final edge and altitude exceeds 0.5 in this independent fixture.
    assert!(expected_tail_motion <= 0.5 * 2e-6);
    fields_unchanged(&mesh, &output);
    let tiny = translated(0.5, [1e-6, 0., 0.]);
    let error = build(&mesh, &all(&mesh), &[seed], &[], &[], &tiny)
        .unwrap_err()
        .to_string();
    assert!(error.contains("wholly ineffective"), "{error}");
}
#[test]
fn a_stationary_remote_tiny_feature_does_not_set_brush_precision_at_unrelated_vertices() {
    let mesh = import(
        "v 0 0 .9\nv 1 0 .9\nv 0 1 .9\nv 0 0 2.28\nv .0000001 0 2.28\nv 0 .0000001 2.28\nf 1 2 3\nf 4 5 6\n",
    );
    let seed = at(&mesh, [0., 0., 0.9]);
    let params = CharacterShapeParams::Sculpt {
        symmetry: None,
        strokes: vec![SculptStroke {
            seed_index: 0,
            radius: 1.0001,
            strength: 1.,
            falloff: Falloff::Smooth,
            brush: SculptBrush::Grab {
                offset: [0., 0., 0.05],
            },
        }],
    };
    let plan = build(&mesh, &all(&mesh), &[seed], &[], &[], &params).unwrap();
    let output = evaluate_reference(&plan).unwrap();
    let expected = f64::from(mesh.vertices[&seed][2]) + f64::from(0.05f32);
    let error = (f64::from(output.vertices[&seed][2]) - expected).abs();
    assert!(error > 1e-10);
    assert!(error < 0.5 * 2e-6);
    assert!((output.vertices[&seed][2] - 0.95).abs() < 1e-7);
    for (&v, p) in &mesh.vertices {
        if p[2] > 2. {
            assert_eq!(output.vertices[&v], *p);
        }
    }
    assert!(plan.vertex_roles["quantized"].contains(&at(&mesh, [1., 0., 0.9])));
    fields_unchanged(&mesh, &output);
}
#[test]
fn one_sided_symmetrize_copies_authored_side_and_preserves_fields() {
    let mut mesh = octahedron();
    let left = at(&mesh, [-1., 0., 0.]);
    let right = at(&mesh, [1., 0., 0.]);
    mesh.vertices.insert(right, [1.01, 0., 0.]);
    let symmetry = x_symmetry();
    let params = CharacterShapeParams::Symmetrize {
        plane: symmetry.plane,
        tolerance: symmetry.tolerance,
        direction: SymmetryDirection::PositiveToNegative,
    };
    let output = apply(&mesh, &[], &[], &[], &params);
    assert_eq!(output.vertices[&left], [-1.01, 0., 0.]);
    assert_eq!(output.vertices[&right], [1.01, 0., 0.]);
    fields_unchanged(&mesh, &output);
}
#[test]
fn all_brushes_are_replayable_and_have_independent_single_seed_expectations() {
    let mesh = sheet();
    let seed = at(&mesh, [1., 0., 0.]);
    for (brush, expected) in [
        (
            SculptBrush::Grab {
                offset: [0., 0., 0.1],
            },
            [1., 0., 0.05],
        ),
        (SculptBrush::Inflate, [1., 0., 0.25]),
        (
            SculptBrush::Crease {
                center: [1., 0., 0.2],
                normal: [0., 0., 1.],
            },
            [1., 0., 0.1],
        ),
        (SculptBrush::Smooth, [1.125, 0.25, 0.]),
    ] {
        let params = CharacterShapeParams::Sculpt {
            strokes: vec![SculptStroke {
                seed_index: 0,
                radius: 0.5,
                strength: 0.5,
                falloff: Falloff::Smooth,
                brush,
            }],
            symmetry: None,
        };
        let bytes = serde_json::to_vec(&params).unwrap();
        let replay = serde_json::from_slice(&bytes).unwrap();
        let output = apply(&mesh, &[seed], &[], &[], &params);
        assert_eq!(output.vertices[&seed], expected);
        assert_eq!(output, apply(&mesh, &[seed], &[], &[], &replay));
        for &v in mesh.vertices.keys().filter(|&&v| v != seed) {
            assert_eq!(output.vertices[&v], mesh.vertices[&v]);
        }
        fields_unchanged(&mesh, &output);
    }
}
#[test]
fn strokes_use_updated_surface_and_keep_pins_and_masks_exact() {
    let mesh = sheet();
    let seed = at(&mesh, [0.; 3]);
    let pin = at(&mesh, [1., 0., 0.]);
    let mask = at(&mesh, [0., 1., 0.]);
    let params = CharacterShapeParams::Sculpt {
        strokes: vec![
            SculptStroke {
                seed_index: 0,
                radius: 3.,
                strength: 0.2,
                falloff: Falloff::Linear,
                brush: SculptBrush::Grab {
                    offset: [0., 0., 0.2]
                }
            };
            3
        ],
        symmetry: None,
    };
    let output = apply(
        &mesh,
        &[seed],
        &[pin],
        &[VertexMaskGroup {
            vertices: vec![mask],
            weight: 0.,
        }],
        &params,
    );
    assert_eq!(output.vertices[&pin], mesh.vertices[&pin]);
    assert_eq!(output.vertices[&mask], mesh.vertices[&mask]);
    assert!((output.vertices[&seed][2] - 0.12).abs() < 1e-7);
}
#[test]
fn invalid_ids_overlapping_masks_nonfinite_parameters_and_inversions_reject_atomically() {
    let mesh = sheet();
    let before = mesh.clone();
    let seed = at(&mesh, [0.; 3]);
    let params = translated(2., [0., 0., 0.1]);
    assert!(build(&mesh, &[VertexId(u64::MAX)], &[], &[], &[], &params).is_err());
    assert!(build(&mesh, &[seed, seed], &[seed], &[], &[], &params).is_err());
    assert!(build(&mesh, &all(&mesh), &[seed, seed], &[], &[], &params).is_err());
    assert!(build(&mesh, &all(&mesh), &[seed], &[seed, seed], &[], &params).is_err());
    let group = VertexMaskGroup {
        vertices: vec![seed],
        weight: 0.5,
    };
    assert!(
        build(
            &mesh,
            &all(&mesh),
            &[seed],
            &[],
            &[group.clone(), group],
            &params
        )
        .is_err()
    );
    for radius in [0., -1., f32::NAN, f32::INFINITY] {
        assert!(
            build(
                &mesh,
                &all(&mesh),
                &[seed],
                &[],
                &[],
                &translated(radius, [0.; 3])
            )
            .is_err()
        );
    }
    assert!(
        build(
            &mesh,
            &all(&mesh),
            &[seed],
            &[],
            &[],
            &translated(0.5, [2., 2., 0.])
        )
        .is_err()
    );
    assert_eq!(mesh, before);
}
#[test]
fn ordinary_polygon_warp_rejects_but_explicit_quad_diagonal_and_attributes_survive() {
    let mut mesh = import("v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nf 1 2 3 4\n");
    let seed = at(&mesh, [0.; 3]);
    let params = translated(0.5, [0., 0., 0.1]);
    assert!(
        build(&mesh, &all(&mesh), &[seed], &[], &[], &params)
            .unwrap_err()
            .to_string()
            .contains("planar")
    );
    mesh.faces.values_mut().next().unwrap().quad_diagonal = Some(QuadDiagonal::OneThree);
    let out = apply(&mesh, &[seed], &[], &[], &params);
    fields_unchanged(&mesh, &out);
}
#[test]
fn representation_and_ambiguous_symmetry_are_rejected() {
    let mut mesh = sheet();
    for p in mesh.vertices.values_mut() {
        p[0] += 1_000_000.;
    }
    let seed = at(&mesh, [1_000_000., 0., 0.]);
    assert!(
        build(
            &mesh,
            &all(&mesh),
            &[seed],
            &[],
            &[],
            &translated(2., [0.01, 0., 0.])
        )
        .is_err()
    );
    let mesh = octahedron();
    let mut symmetry = x_symmetry();
    symmetry.tolerance = 4.;
    assert!(
        symmetry_mapping(&mesh, &all(&mesh), symmetry.plane, symmetry.tolerance)
            .unwrap_err()
            .to_string()
            .contains("ambiguous")
    );
}

fn paired_components(second_height: f32) -> PolyMesh {
    let mut text = String::new();
    for (center, height) in [(0., 2.), (6., second_height)] {
        for p in [
            [center + 1., 0., 0.],
            [center, 1., 0.],
            [center - 1., 0., 0.],
            [center, -1., 0.],
            [center, 0., height],
            [center, 0., -1.],
        ] {
            text.push_str(&format!("v {} {} {}\n", p[0], p[1], p[2]));
        }
    }
    for offset in [0, 6] {
        for [a, b, c] in [
            [1, 2, 5],
            [2, 3, 5],
            [3, 4, 5],
            [4, 1, 5],
            [2, 1, 6],
            [3, 2, 6],
            [4, 3, 6],
            [1, 4, 6],
        ] {
            text.push_str(&format!("f {} {} {}\n", a + offset, b + offset, c + offset));
        }
    }
    import(&text)
}
fn component_volume(mesh: &PolyMesh, positive: bool) -> f64 {
    let mut component = mesh.clone();
    component
        .faces
        .retain(|_, f| (mesh.vertices[&f.vertices[0]][0] > 3.) == positive);
    signed_volume(&component)
}
#[test]
fn disconnected_closed_components_preserve_their_own_volumes_with_symmetry_and_landmarks() {
    let mesh = paired_components(2.);
    let pins = [at(&mesh, [0., 0., 2.]), at(&mesh, [6., 0., 2.])];
    let symmetry = SymmetryConstraint {
        plane: SymmetryPlane {
            origin: [3., 0., 0.],
            normal: [1., 0., 0.],
        },
        tolerance: 0.01,
    };
    let params = CharacterShapeParams::VolumeRelax {
        iterations: 3,
        strength: 0.25,
        symmetry: Some(symmetry),
    };
    let output = apply(&mesh, &[], &pins, &[], &params);
    assert_ne!(mesh.vertices, output.vertices);
    for pin in pins {
        assert_eq!(mesh.vertices[&pin], output.vertices[&pin]);
    }
    for side in [false, true] {
        assert!((component_volume(&output, side) - component_volume(&mesh, side)).abs() < 4e-6);
    }
    let pairs = symmetry_mapping(&mesh, &all(&mesh), symmetry.plane, symmetry.tolerance).unwrap();
    for (&a, &b) in &pairs {
        let p = output.vertices[&a];
        let q = output.vertices[&b];
        assert!((p[0] + q[0] - 6.).abs() < 1e-6);
        assert!((p[1] - q[1]).abs() < 1e-6);
        assert!((p[2] - q[2]).abs() < 1e-6);
    }
}
#[test]
fn incompatible_symmetric_component_volumes_are_rejected_instead_of_claiming_preservation() {
    let mesh = paired_components(3.);
    let params = CharacterShapeParams::VolumeRelax {
        iterations: 1,
        strength: 0.1,
        symmetry: Some(SymmetryConstraint {
            plane: SymmetryPlane {
                origin: [3., 0., 0.],
                normal: [1., 0., 0.],
            },
            tolerance: 1.01,
        }),
    };
    let before = mesh.clone();
    let error = build(&mesh, &all(&mesh), &[], &[], &[], &params)
        .unwrap_err()
        .to_string();
    assert!(error.contains("converge"), "{error}");
    assert_eq!(mesh, before);
}
