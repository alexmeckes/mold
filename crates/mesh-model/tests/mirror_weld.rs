use mesh_model::{
    mirror_weld::{Axis, Params, Side},
    *,
};
use std::collections::BTreeMap;
fn plain_half() -> PolyMesh {
    obj::import_obj(
        include_str!("fixtures/mirror-weld-half-housing.obj"),
        &obj::ImportOptions::default(),
        1,
    )
    .unwrap()
    .mesh
}
fn half() -> PolyMesh {
    let mut mesh = plain_half();
    for (&id, face) in &mut mesh.faces {
        face.material = id.0 as u32;
        face.shading = FaceShading::Smooth;
        face.corner_uvs = vec![[0.1, 0.2], [0.3, 0.4], [0.5, 0.6], [0.7, 0.8]];
        mesh.game_attributes.uv1.insert(
            id,
            vec![[0.125, 0.25], [0.375, 0.5], [0.625, 0.75], [0.875, 1.]],
        );
        mesh.game_attributes.colors.insert(
            id,
            vec![
                [1., 0., 0., 1.],
                [0., 1., 0., 1.],
                [0., 0., 1., 1.],
                [1.; 4],
            ],
        );
    }
    for (&id, edge) in &mut mesh.edges {
        edge.seam = id.0 % 2 == 0;
        edge.crease = 0.5;
    }
    validate(&mesh).unwrap();
    mesh
}
fn params() -> Params {
    Params {
        axis: Axis::X,
        offset: 0.,
        side: Side::Positive,
    }
}
fn seam(mesh: &PolyMesh, axis: usize, offset: f32) -> Vec<EdgeId> {
    mesh.edges
        .iter()
        .filter(|(_, e)| e.vertices.iter().all(|v| mesh.vertices[v][axis] == offset))
        .map(|(&id, _)| id)
        .collect()
}
fn operation(mesh: &PolyMesh, p: Params) -> Operation {
    let k = match p.axis {
        Axis::X => 0,
        Axis::Y => 1,
        Axis::Z => 2,
    };
    Operation::MirrorWeld {
        faces: mesh.faces.keys().copied().collect(),
        seam: seam(mesh, k, p.offset as f32),
        params: Box::new(p),
    }
}
fn source_bits(mesh: &PolyMesh) -> Vec<u8> {
    serde_json::to_vec(mesh).unwrap()
}
fn unchanged(source: &PolyMesh, out: &PolyMesh) {
    for (id, p) in &source.vertices {
        assert_eq!(p.map(f32::to_bits), out.vertices[id].map(f32::to_bits));
    }
    for (id, f) in &source.faces {
        assert_eq!(
            serde_json::to_vec(f).unwrap(),
            serde_json::to_vec(&out.faces[id]).unwrap()
        );
    }
    for (id, e) in &source.edges {
        assert_eq!(
            serde_json::to_vec(e).unwrap(),
            serde_json::to_vec(&out.edges[id]).unwrap()
        );
    }
    for (id, values) in &source.game_attributes.uv1 {
        assert_eq!(&out.game_attributes.uv1[id], values);
    }
    for (id, values) in &source.game_attributes.colors {
        assert_eq!(&out.game_attributes.colors[id], values);
    }
}
fn volume(mesh: &PolyMesh) -> f64 {
    let triangles = triangulate(mesh).unwrap();
    triangles
        .mesh
        .triangles
        .iter()
        .map(|t| {
            let [a, b, c] = t.map(|i| triangles.mesh.positions[i as usize].map(f64::from));
            (a[0] * (b[1] * c[2] - b[2] * c[1])
                + a[1] * (b[2] * c[0] - b[0] * c[2])
                + a[2] * (b[0] * c[1] - b[1] * c[0]))
                / 6.
        })
        .sum()
}
#[test]
fn mirror_weld_completes_frozen_half_housing_where_ordinary_mirror_rejects() {
    let source = half();
    let before = source_bits(&source);
    // Match the public frozen geometric rejection fixture before optional
    // channels are authored; legacy repetition rejects those channels earlier.
    let legacy_source = plain_half();
    let ordinary = Operation::Mirror {
        faces: legacy_source.faces.keys().copied().collect(),
        origin: [0.; 3],
        normal: [1., 0., 0.],
        keep_original: true,
    };
    assert!(matches!(
        plan(&legacy_source, &ordinary),
        Err(ModelError::Intersection { .. })
    ));
    let planned = plan(&source, &operation(&source, params())).unwrap();
    assert!(planned.literal_positions);
    let mesh = evaluate_reference(&planned).unwrap();
    validate(&mesh).unwrap();
    unchanged(&source, &mesh);
    assert_eq!(source_bits(&source), before);
    assert_eq!(planned.output_roles["original"].len(), 5);
    assert_eq!(planned.output_roles["mirrored"].len(), 5);
    assert_eq!(planned.vertex_roles["seam"].len(), 4);
    assert_eq!(planned.vertex_roles["created"].len(), 4);
    assert_eq!(mesh.vertices.len(), 12);
    assert_eq!(mesh.faces.len(), 10);
    assert_eq!(
        mesh.vertices.len() as i64 - mesh.edges.len() as i64 + mesh.faces.len() as i64,
        2
    );
    assert!((volume(&mesh) - 8.).abs() < 1e-10);
    for edge in &planned.edge_roles["seam"] {
        let edge = &mesh.edges[edge];
        assert_eq!(
            mesh.faces
                .values()
                .filter(|f| f.vertices.contains(&edge.vertices[0])
                    && f.vertices.contains(&edge.vertices[1]))
                .count(),
            2
        );
    }
    let mut incidence = BTreeMap::<[VertexId; 2], usize>::new();
    for face in mesh.faces.values() {
        for i in 0..face.vertices.len() {
            let mut pair = [
                face.vertices[i],
                face.vertices[(i + 1) % face.vertices.len()],
            ];
            pair.sort();
            *incidence.entry(pair).or_default() += 1;
        }
    }
    assert!(incidence.values().all(|n| *n == 2));
    for id in &planned.output_roles["mirrored"] {
        let owner = planned.provenance[id][0];
        let old = &source.faces[&owner];
        let new = &mesh.faces[id];
        assert_eq!(new.material, old.material);
        assert_eq!(new.shading, old.shading);
        let mut uv = old.corner_uvs.clone();
        uv[1..].reverse();
        assert_eq!(new.corner_uvs, uv);
        let mut uv1 = source.game_attributes.uv1[&owner].clone();
        uv1[1..].reverse();
        assert_eq!(mesh.game_attributes.uv1[id], uv1);
        let mut colors = source.game_attributes.colors[&owner].clone();
        colors[1..].reverse();
        assert_eq!(mesh.game_attributes.colors[id], colors);
    }
}
#[test]
fn mirror_weld_supports_three_axes_both_sides_offsets_width_edits_and_signed_zero() {
    for axis in 0..3 {
        for side in [-1., 1.] {
            for offset in [0., 0.125] {
                for reach in [1., 1.25] {
                    let mut source = half();
                    for p in source.vertices.values_mut() {
                        let x = p[0];
                        p[0] = p[axis];
                        p[axis] = offset + side * x * reach;
                    }
                    let p = Params {
                        axis: [Axis::X, Axis::Y, Axis::Z][axis],
                        offset: f64::from(offset),
                        side: if side > 0. {
                            Side::Positive
                        } else {
                            Side::Negative
                        },
                    };
                    // Permuting X with Y/Z reverses handedness; a negative retained side
                    // reverses it once more. Restore outward winding when parity is odd.
                    if (axis != 0) ^ (side < 0.) {
                        for f in source.faces.values_mut() {
                            f.vertices[1..].reverse();
                            f.corner_uvs[1..].reverse();
                        }
                        for values in source.game_attributes.uv1.values_mut() {
                            values[1..].reverse();
                        }
                        for values in source.game_attributes.colors.values_mut() {
                            values[1..].reverse();
                        }
                    }
                    let planned = plan(&source, &operation(&source, p)).unwrap();
                    let out = evaluate_reference(&planned).unwrap();
                    unchanged(&source, &out);
                    assert!((volume(&out) - 8. * f64::from(reach)).abs() < 1e-8);
                    for vertex in &planned.vertex_roles["created"] {
                        let reflected = out.vertices[vertex];
                        assert!(
                            (f64::from(reflected[axis]) - f64::from(offset)) * f64::from(side) < 0.
                        );
                    }
                }
            }
        }
    }
    let mut source = half();
    for p in source.vertices.values_mut() {
        if p[0] == 0. {
            p[0] = -0.;
        }
        if p[1] == -1. {
            p[1] = -0.;
        }
    }
    let planned = plan(&source, &operation(&source, params())).unwrap();
    let out = evaluate_reference(&planned).unwrap();
    unchanged(&source, &out);
    assert!(
        planned.vertex_roles["seam"]
            .iter()
            .all(|id| out.vertices[id][0].to_bits() == (-0.0f32).to_bits())
    );
    assert!(
        planned.vertex_roles["created"]
            .iter()
            .filter(|id| out.vertices[id][1] == 0.)
            .all(|id| out.vertices[id][1].to_bits() == (-0.0f32).to_bits())
    );
}
#[test]
fn mirror_weld_rejects_off_plane_incomplete_seam_side_closed_source_and_capacity_atomically() {
    let source = half();
    let before = source_bits(&source);
    let edges = seam(&source, 0, 0.);
    let faces = source.faces.keys().copied().collect::<Vec<_>>();
    let mut cases = vec![
        Operation::MirrorWeld {
            faces: faces.clone(),
            seam: edges[..3].to_vec(),
            params: Box::new(params()),
        },
        Operation::MirrorWeld {
            faces: faces[..4].to_vec(),
            seam: edges.clone(),
            params: Box::new(params()),
        },
    ];
    let mut wrong = params();
    wrong.side = Side::Negative;
    cases.push(operation(&source, wrong));
    let mut offset = params();
    offset.offset = f64::from_bits(1);
    cases.push(Operation::MirrorWeld {
        faces: faces.clone(),
        seam: edges.clone(),
        params: Box::new(offset),
    });
    let mut duplicate = edges.clone();
    duplicate.push(edges[0]);
    cases.push(Operation::MirrorWeld {
        faces: faces.clone(),
        seam: duplicate,
        params: Box::new(params()),
    });
    for op in cases {
        assert!(plan(&source, &op).is_err());
        assert_eq!(source_bits(&source), before);
    }
    let mut exhausted = source.clone();
    exhausted.next_id = u64::MAX;
    let old = source_bits(&exhausted);
    assert!(plan(&exhausted, &operation(&exhausted, params())).is_err());
    assert_eq!(source_bits(&exhausted), old);
    let closed = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box { size: [2.; 3] }),
        )
        .unwrap(),
    )
    .unwrap();
    assert!(
        plan(
            &closed,
            &Operation::MirrorWeld {
                faces: closed.faces.keys().copied().collect(),
                seam: edges,
                params: Box::new(params())
            }
        )
        .is_err()
    );
}

#[test]
fn mirror_weld_preserves_explicit_warped_quad_diagonals_and_triangle_orientation() {
    let mut source = half();
    let vertex = *source
        .vertices
        .iter()
        .find(|(_, p)| **p == [1., 1., 1.])
        .unwrap()
        .0;
    source.vertices.get_mut(&vertex).unwrap()[0] = 1.25;
    let face = *source
        .faces
        .iter()
        .find(|(_, face)| face.vertices.iter().all(|v| source.vertices[v][0] > 0.))
        .unwrap()
        .0;
    source.faces.get_mut(&face).unwrap().quad_diagonal = Some(QuadDiagonal::OneThree);
    validate(&source).unwrap();
    let before = source_bits(&source);
    let planned = plan(&source, &operation(&source, params())).unwrap();
    let out = evaluate_reference(&planned).unwrap();
    validate(&out).unwrap();
    unchanged(&source, &out);
    for id in &planned.output_roles["mirrored"] {
        let owner = planned.provenance[id][0];
        let old = &source.faces[&owner];
        let new = &out.faces[id];
        assert_eq!(new.quad_diagonal, old.quad_diagonal);
        let mut original = old.vertices.clone();
        original[1..].reverse();
        for (&new, &old) in new.vertices.iter().zip(&original) {
            let mut expected = source.vertices[&old];
            if expected[0] != 0. {
                expected[0] = -expected[0];
            }
            assert_eq!(
                out.vertices[&new].map(f32::to_bits),
                expected.map(f32::to_bits)
            );
        }
    }
    assert_eq!(source_bits(&source), before);
}
#[test]
fn mirror_weld_rejects_multiple_complete_components_and_f64_unresolved_reflection() {
    let source = plain_half();
    let doubled = evaluate_reference(
        &plan(
            &source,
            &Operation::LinearArray {
                faces: source.faces.keys().copied().collect(),
                offset: [0., 4., 0.],
                count: 2,
            },
        )
        .unwrap(),
    )
    .unwrap();
    let before = source_bits(&doubled);
    let error = plan(&doubled, &operation(&doubled, params()))
        .unwrap_err()
        .to_string();
    assert!(error.contains("exactly one complete"), "{error}");
    assert_eq!(source_bits(&doubled), before);
    // The half below x=1 is representable, but its exact reflection lies halfway
    // between 1 and next_up(1). Rounding back onto the seam must not weld away it.
    let mut thin = half();
    let width = 2f32.powi(-24);
    for p in thin.vertices.values_mut() {
        p[0] = 1. - width * p[0];
        p[1] *= 8. * width;
        p[2] *= 8. * width;
    }
    for face in thin.faces.values_mut() {
        face.vertices[1..].reverse();
        face.corner_uvs[1..].reverse();
    }
    for values in thin.game_attributes.uv1.values_mut() {
        values[1..].reverse();
    }
    for values in thin.game_attributes.colors.values_mut() {
        values[1..].reverse();
    }
    validate(&thin).unwrap();
    let before = source_bits(&thin);
    let error = plan(
        &thin,
        &operation(
            &thin,
            Params {
                axis: Axis::X,
                offset: 1.,
                side: Side::Negative,
            },
        ),
    )
    .unwrap_err()
    .to_string();
    assert!(error.contains("local precision"), "{error}");
    assert_eq!(source_bits(&thin), before);
}

#[test]
fn mirror_weld_retains_global_contact_and_closed_orientation_guards() {
    let mut input = include_str!("fixtures/mirror-weld-half-housing.obj").to_owned();
    input.push_str("v -1.25 -0.25 -0.25\nv -0.75 -0.25 -0.25\nv -0.75 0.25 -0.25\nv -1.25 0.25 -0.25\nv -1.25 -0.25 0.25\nv -0.75 -0.25 0.25\nv -0.75 0.25 0.25\nv -1.25 0.25 0.25\nf 9 12 11 10\nf 13 14 15 16\nf 9 10 14 13\nf 10 11 15 14\nf 11 12 16 15\nf 12 9 13 16\n");
    let compound = obj::import_obj(&input, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh;
    validate(&compound).unwrap();
    let before = source_bits(&compound);
    let crossing_operation = Operation::MirrorWeld {
        faces: compound.faces.keys().take(5).copied().collect(),
        seam: seam(&compound, 0, 0.),
        params: Box::new(params()),
    };
    assert!(matches!(
        plan(&compound, &crossing_operation),
        Err(ModelError::Intersection { .. })
    ));
    assert_eq!(source_bits(&compound), before);
    let mut inward = half();
    for face in inward.faces.values_mut() {
        face.vertices[1..].reverse();
        face.corner_uvs[1..].reverse();
    }
    for values in inward.game_attributes.uv1.values_mut() {
        values[1..].reverse();
    }
    for values in inward.game_attributes.colors.values_mut() {
        values[1..].reverse();
    }
    validate(&inward).unwrap();
    let before = source_bits(&inward);
    let error = plan(&inward, &operation(&inward, params()))
        .unwrap_err()
        .to_string();
    assert!(error.contains("orientation"), "{error}");
    assert_eq!(source_bits(&inward), before);
}
