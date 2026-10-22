use mesh_model::shell_finish::*;
use mesh_model::*;
fn sheet() -> PolyMesh {
    evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Plane { size: [4., 4.] }),
        )
        .unwrap(),
    )
    .unwrap()
}
#[test]
fn attributed_shell_reverses_back_and_authors_nondegenerate_rims() {
    let mut m = sheet();
    let f = *m.faces.keys().next().unwrap();
    m.faces.get_mut(&f).unwrap().quad_diagonal = Some(QuadDiagonal::ZeroTwo);
    m.game_attributes
        .uv1
        .insert(f, vec![[0., 0.], [1., 0.], [1., 1.], [0., 1.]]);
    m.game_attributes.colors.insert(
        f,
        vec![
            [0., 0., 0., 1.],
            [1., 0., 0., 1.],
            [1., 1., 0., 1.],
            [0., 1., 0., 1.],
        ],
    );
    let before = m.clone();
    let r = finish(
        &m,
        &[f],
        &ShellParams {
            thickness: 0.4,
            material: 3,
            rim: RimProfile::Straight,
        },
    )
    .unwrap();
    assert_eq!(m, before);
    assert_eq!(r.mesh.faces[&f], m.faces[&f]);
    let b = r.roles["back"][0];
    assert_eq!(r.mesh.faces[&b].quad_diagonal, Some(QuadDiagonal::OneThree));
    assert_eq!(
        r.mesh.game_attributes.colors[&b],
        m.game_attributes.colors[&f]
            .iter()
            .rev()
            .copied()
            .collect::<Vec<_>>()
    );
    for &id in &r.roles["rim"] {
        let uv = &r.mesh.faces[&id].corner_uvs;
        assert!((uv[1][0] - uv[0][0]) * (uv[2][1] - uv[1][1]) > 0.);
        assert_eq!(&r.mesh.game_attributes.uv1[&id], uv);
    }
    validate(&r.mesh).unwrap();
}
#[test]
fn bounded_profiles_are_closed_and_atomic() {
    let m = sheet();
    let fs = m.faces.keys().copied().collect::<Vec<_>>();
    for rim in [
        RimProfile::Chamfer { width: 0.1 },
        RimProfile::Round {
            width: 0.1,
            segments: 4,
        },
    ] {
        let r = finish(
            &m,
            &fs,
            &ShellParams {
                thickness: 0.4,
                material: 2,
                rim,
            },
        )
        .unwrap();
        validate(&r.mesh).unwrap();
        assert_eq!(r.mesh.game_attributes, m.game_attributes);
        assert!(!r.roles["rim"].is_empty());
        let mut volume = 0f64;
        for id in &r.roles["faces"] {
            let f = &r.mesh.faces[id];
            for tri in face_triangles(&r.mesh, f).unwrap() {
                let [a, b, c] = tri.map(|i| r.mesh.vertices[&f.vertices[i]].map(f64::from));
                volume += (a[0] * (b[1] * c[2] - b[2] * c[1])
                    + a[1] * (b[2] * c[0] - b[0] * c[2])
                    + a[2] * (b[0] * c[1] - b[1] * c[0]))
                    / 6.;
            }
        }
        assert!(volume > 0.);
    }
    let before = m.clone();
    assert!(
        finish(
            &m,
            &fs,
            &ShellParams {
                thickness: 0.4,
                material: 2,
                rim: RimProfile::Chamfer { width: 0.3 }
            }
        )
        .is_err()
    );
    assert_eq!(m, before);
}
#[test]
fn curved_vented_shoulder_fixture() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../artifacts/curved-surface-detailing/verified/shoulder-final");
    let m: PolyMesh =
        serde_json::from_slice(&std::fs::read(root.join("mesh.json")).unwrap()).unwrap();
    let doc: serde_json::Value =
        serde_json::from_slice(&std::fs::read(root.join("document.json")).unwrap()).unwrap();
    let fs = doc["payload"]["content"]["outputs"]["body_part.faces"]["entities"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| FaceId(x["id"].as_u64().unwrap()))
        .collect::<Vec<_>>();
    for rim in [
        RimProfile::Straight,
        RimProfile::Chamfer { width: 0.005 },
        RimProfile::Round {
            width: 0.005,
            segments: 3,
        },
    ] {
        let r = finish(
            &m,
            &fs,
            &ShellParams {
                thickness: 0.02,
                material: 0,
                rim,
            },
        )
        .unwrap();
        assert_eq!(r.roles["front"], fs);
        for (&parent, &child) in fs.iter().zip(&r.roles["back"]) {
            assert_eq!(
                r.mesh.game_attributes.uv1[&child],
                m.game_attributes.uv1[&parent]
                    .iter()
                    .rev()
                    .copied()
                    .collect::<Vec<_>>()
            );
            assert_eq!(
                r.mesh.game_attributes.colors[&child],
                m.game_attributes.colors[&parent]
                    .iter()
                    .rev()
                    .copied()
                    .collect::<Vec<_>>()
            );
            assert_eq!(r.mesh.faces[&child].material, m.faces[&parent].material);
            assert_eq!(r.mesh.faces[&child].shading, m.faces[&parent].shading);
        }
        for &id in &r.roles["rim"] {
            let c = &r.mesh.game_attributes.colors[&id];
            assert_eq!(c[0], c[3]);
            assert_eq!(c[1], c[2]);
            let parent = r.provenance[&id][0];
            assert!(m.game_attributes.colors[&parent].contains(&c[0]));
            assert!(m.game_attributes.colors[&parent].contains(&c[1]));
            let uv = &r.mesh.faces[&id].corner_uvs;
            assert!((uv[1][0] as f64 - uv[0][0] as f64) * (uv[2][1] as f64 - uv[1][1] as f64) > 0.);
        }
        for (&id, f) in &m.faces {
            if !fs.contains(&id) {
                assert_eq!(&r.mesh.faces[&id], f);
                assert_eq!(r.mesh.game_attributes.uv1[&id], m.game_attributes.uv1[&id]);
            }
        }
        validate(&r.mesh).unwrap();
        let mut counts = std::collections::BTreeMap::new();
        for id in &r.roles["faces"] {
            let f = &r.mesh.faces[id];
            for (i, j) in f.boundary_corner_pairs().unwrap() {
                let mut p = [f.vertices[i], f.vertices[j]];
                p.sort();
                *counts.entry(p).or_insert(0) += 1;
            }
        }
        assert!(counts.values().all(|&n| n == 2));
    }
}
#[test]
fn legacy_solidify_preserves_attributed_charts_and_rim_ancestry() {
    let mut m = sheet();
    let f = *m.faces.keys().next().unwrap();
    m.game_attributes
        .uv1
        .insert(f, vec![[0., 0.], [1., 0.], [1., 1.], [0., 1.]]);
    let p = plan(
        &m,
        &Operation::Game(game::GameOperation::Edit {
            faces: vec![f],
            edit: game::Edit::Solidify {
                thickness: 0.2,
                material: 4,
            },
        }),
    )
    .unwrap();
    let out = evaluate_reference(&p).unwrap();
    assert_eq!(out.game_attributes.uv1[&f], m.game_attributes.uv1[&f]);
    for &id in &p.output_roles["rim"] {
        assert_eq!(p.provenance[&id], vec![f]);
        assert_eq!(
            out.faces[&id].corner_uvs,
            vec![[0., 0.], [1., 0.], [1., 1.], [0., 1.]]
        );
        assert!(out.game_attributes.uv1.contains_key(&id));
    }
}
