use mesh_model::*;

fn cube() -> PolyMesh {
    evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box { size: [4.; 3] }),
        )
        .unwrap(),
    )
    .unwrap()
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

fn author(m: &mut PolyMesh, uv1: bool, colors: bool) {
    for (&id, f) in &mut m.faces {
        f.material = 7;
        if uv1 {
            m.game_attributes.uv1.insert(
                id,
                (0..f.vertices.len())
                    .map(|i| [i as f32 * 0.1, id.0 as f32 * 0.02])
                    .collect(),
            );
        }
        if colors {
            m.game_attributes.colors.insert(
                id,
                (0..f.vertices.len())
                    .map(|i| [i as f32 * 0.1, 0.3, 0.6, 1.])
                    .collect(),
            );
        }
    }
    for edge in m.edges.values_mut() {
        edge.seam = true;
        edge.crease = 0.6;
    }
}

fn check_step(source: &PolyMesh, face: FaceId, extrude: bool) -> PolyMesh {
    let before = source.clone();
    let op = if extrude {
        Operation::Extrude {
            faces: vec![face],
            offset: [0., 0., 0.5],
        }
    } else {
        Operation::Inset {
            face,
            distance: 0.25,
        }
    };
    let p = plan(source, &op).unwrap();
    let out = evaluate_reference(&p).unwrap();
    validate(&out).unwrap();
    assert_eq!(source, &before);
    assert_eq!(p.output_roles["cap"], vec![face]);
    let cap = &out.faces[&face];
    let original = &source.faces[&face];
    assert_eq!(cap.material, original.material);
    assert_eq!(cap.shading, original.shading);
    assert_eq!(cap.corner_uvs, original.corner_uvs);
    assert_eq!(
        out.game_attributes.uv1.get(&face),
        source.game_attributes.uv1.get(&face)
    );
    assert_eq!(
        out.game_attributes.colors.get(&face),
        source.game_attributes.colors.get(&face)
    );
    for (&id, old) in &source.faces {
        if id != face {
            assert_eq!(&out.faces[&id], old);
            assert_eq!(
                out.game_attributes.uv1.get(&id),
                source.game_attributes.uv1.get(&id)
            );
            assert_eq!(
                out.game_attributes.colors.get(&id),
                source.game_attributes.colors.get(&id)
            );
        }
    }
    let sides = &p.output_roles[if extrude { "sides" } else { "rim" }];
    assert_eq!(sides.len(), original.vertices.len());
    for &side in sides {
        let sf = &out.faces[&side];
        let i = original
            .vertices
            .iter()
            .position(|&v| v == sf.vertices[0])
            .unwrap();
        let j = (i + 1) % original.vertices.len();
        assert_eq!(sf.vertices[1], original.vertices[j]);
        assert_eq!(sf.material, original.material);
        assert_eq!(p.provenance[&side], vec![face]);
        if !extrude {
            assert_eq!(
                sf.corner_uvs,
                vec![
                    original.corner_uvs[i],
                    original.corner_uvs[j],
                    original.corner_uvs[j],
                    original.corner_uvs[i]
                ]
            );
        }
        if let Some(values) = source.game_attributes.uv1.get(&face) {
            assert_eq!(
                out.game_attributes.uv1[&side],
                vec![values[i], values[j], values[j], values[i]]
            );
        } else {
            assert!(!out.game_attributes.uv1.contains_key(&side));
        }
        if let Some(values) = source.game_attributes.colors.get(&face) {
            assert_eq!(
                out.game_attributes.colors[&side],
                vec![values[i], values[j], values[j], values[i]]
            );
        } else {
            assert!(!out.game_attributes.colors.contains_key(&side));
        }
    }
    for i in 0..cap.vertices.len() {
        let j = (i + 1) % cap.vertices.len();
        let edge = out
            .edges
            .values()
            .find(|e| {
                e.vertices.contains(&cap.vertices[i]) && e.vertices.contains(&cap.vertices[j])
            })
            .unwrap();
        assert!(edge.seam);
        assert_eq!(edge.crease, 0.6);
    }
    out
}

#[test]
fn inset_extrude_inset_preserves_independent_optional_channels_and_cap_flags() {
    for (uv1, colors) in [(true, false), (false, true), (true, true)] {
        let mut m = cube();
        author(&mut m, uv1, colors);
        let top = select_normal(&m, [0., 0., 1.], 0.999).unwrap()[0];
        let inset = check_step(&m, top, false);
        assert!((volume(&inset) - 64.).abs() < 1e-5);
        let raised = check_step(&inset, top, true);
        assert!((volume(&raised) - (64. + 3.5 * 3.5 * 0.5)).abs() < 1e-5);
        let detail = check_step(&raised, top, false);
        assert!((volume(&detail) - volume(&raised)).abs() < 1e-5);
    }
}

#[test]
fn oversized_attributed_inset_rejects_without_changing_source() {
    let mut m = cube();
    author(&mut m, true, true);
    let top = select_normal(&m, [0., 0., 1.], 0.999).unwrap()[0];
    let before = m.clone();
    assert!(
        plan(
            &m,
            &Operation::Inset {
                face: top,
                distance: 3.
            }
        )
        .is_err()
    );
    assert_eq!(m, before);
}
