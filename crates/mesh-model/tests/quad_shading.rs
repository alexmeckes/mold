use mesh_model::*;
fn primitive(p: Primitive) -> PolyMesh {
    evaluate_reference(&plan(&PolyMesh::default(), &Operation::Primitive(p)).unwrap()).unwrap()
}
#[test]
fn nonplanar_quad_requires_declaration_and_preserves_selected_diagonal() {
    let mut m = primitive(Primitive::Plane { size: [2.; 2] });
    let face = *m.faces.keys().next().unwrap();
    let ids = m.faces[&face].vertices.clone();
    m.vertices.get_mut(&ids[2]).unwrap()[2] = 0.5;
    assert!(validate(&m).is_err());
    m.faces.get_mut(&face).unwrap().quad_diagonal = Some(QuadDiagonal::ZeroTwo);
    validate(&m).unwrap();
    assert_eq!(
        face_triangles(&m, &m.faces[&face]).unwrap(),
        [[0, 1, 2], [0, 2, 3]]
    );
    m.faces.get_mut(&face).unwrap().quad_diagonal = Some(QuadDiagonal::OneThree);
    validate(&m).unwrap();
    assert_eq!(
        face_triangles(&m, &m.faces[&face]).unwrap(),
        [[0, 1, 3], [1, 2, 3]]
    );
    for scale in [1e-30f32, 1e30] {
        let mut scaled = m.clone();
        for p in scaled.vertices.values_mut() {
            for x in p {
                *x *= scale;
            }
        }
        validate(&scaled).unwrap();
        assert_eq!(
            face_triangles(&scaled, &scaled.faces[&face]).unwrap(),
            [[0, 1, 3], [1, 2, 3]]
        );
    }
    let encoded = serde_json::to_string(&m).unwrap();
    assert_eq!(serde_json::from_str::<PolyMesh>(&encoded).unwrap(), m);
    let p = m.vertices[&ids[1]];
    m.vertices.insert(ids[1], m.vertices[&ids[2]]);
    m.vertices.insert(ids[2], p);
    assert!(validate(&m).is_err());
}
#[test]
fn declared_quad_rejects_fold_degeneracy_and_nonquad_metadata() {
    let mut m = primitive(Primitive::Plane { size: [2.; 2] });
    let face = *m.faces.keys().next().unwrap();
    let ids = m.faces[&face].vertices.clone();
    m.faces.get_mut(&face).unwrap().quad_diagonal = Some(QuadDiagonal::ZeroTwo);
    m.vertices.insert(ids[3], m.vertices[&ids[1]]);
    assert!(validate(&m).is_err());
    for (id, p) in ids
        .iter()
        .zip([[0., 0., 0.], [1., 0., 0.], [1., 1., 0.], [1., 0., 1.]])
    {
        m.vertices.insert(*id, p);
    }
    assert!(
        validate(&m).is_err(),
        "oppositely oriented folded triangles"
    );
    let mut cube = primitive(Primitive::Cone {
        radius: 1.,
        height: 2.,
        segments: 8,
    });
    cube.faces.values_mut().next().unwrap().quad_diagonal = Some(QuadDiagonal::ZeroTwo);
    assert!(validate(&cube).is_err());
}
#[test]
fn smooth_normals_split_on_flat_faces_and_creased_edges() {
    let mut m = primitive(Primitive::Box { size: [2.; 3] });
    let flat = shading::corner_normals(&m).unwrap();
    for f in m.faces.values_mut() {
        f.shading = FaceShading::Smooth;
    }
    let smooth = shading::corner_normals(&m).unwrap();
    assert_ne!(flat, smooth);
    for n in smooth.iter().flatten() {
        assert!((n.iter().map(|x| x * x).sum::<f32>() - 1.).abs() < 1e-6);
    }
    let t = triangulate(&m).unwrap();
    for (i, a) in t.mesh.triangles.iter().enumerate() {
        for (j, b) in t.mesh.triangles.iter().enumerate() {
            for (ka, va) in a.iter().enumerate() {
                for (kb, vb) in b.iter().enumerate() {
                    if va == vb {
                        assert_eq!(smooth[i][ka], smooth[j][kb]);
                    }
                }
            }
        }
    }
    let face = *m.faces.keys().next().unwrap();
    m.faces.get_mut(&face).unwrap().shading = FaceShading::Flat;
    let mixed = shading::corner_normals(&m).unwrap();
    assert_ne!(mixed, smooth);
    for (i, &id) in t.triangle_faces.iter().enumerate() {
        if id == face {
            assert_eq!(mixed[i], flat[i]);
        }
    }
    m.faces.get_mut(&face).unwrap().shading = FaceShading::Smooth;
    for e in m.edges.values_mut() {
        e.crease = 1.;
    }
    assert_eq!(shading::corner_normals(&m).unwrap(), flat);
    let face = *m.faces.keys().next().unwrap();
    let p = plan(
        &m,
        &Operation::FaceSplit {
            face,
            a: m.faces[&face].vertices[0],
            b: m.faces[&face].vertices[2],
        },
    )
    .unwrap();
    let out = evaluate_reference(&p).unwrap();
    assert!(out.faces.values().all(|f| f.shading == FaceShading::Smooth));
}
