use mesh_model::*;
use std::collections::BTreeMap;

fn fixture() -> PolyMesh {
    let mut mesh = obj::import_obj(
        "v 0 0 0\nv 1 0 0\nv 2 0 0\nv 0 1 0\nv 1 1 0\nv 2 1 0\nf 1 2 5\nf 1 5 4\nf 2 3 6 5\n",
        &obj::ImportOptions::default(),
        1,
    )
    .unwrap()
    .mesh;
    let warped = *mesh
        .vertices
        .iter()
        .find(|(_, p)| **p == [2., 1., 0.])
        .unwrap()
        .0;
    mesh.vertices.get_mut(&warped).unwrap()[2] = 0.1;
    for (&id, face) in &mut mesh.faces {
        if face.vertices.len() == 4 {
            face.quad_diagonal = Some(QuadDiagonal::OneThree);
        }
        face.material = id.0 as u32;
        face.shading = FaceShading::Smooth;
        mesh.game_attributes.uv1.insert(id, face.corner_uvs.clone());
        mesh.game_attributes
            .colors
            .insert(id, vec![[0.2, 0.4, 0.6, 1.]; face.vertices.len()]);
    }
    for edge in mesh.edges.values_mut() {
        edge.seam = true;
        edge.crease = 0.7;
    }
    validate(&mesh).unwrap();
    mesh
}

fn curved(faces: Vec<FaceId>, distance: f32) -> Operation {
    Operation::ExtrudeCurvedRegion {
        faces,
        params: curved_region_extrude::Params {
            direction: [0., 0., 1.],
            tangent: [1., 0., 0.],
            pivot: [0., 0., 0.],
            offset: [0., 0., distance],
            scale: [1., 1.],
            twist_degrees: 0.,
            segments: 2,
        },
    }
}
fn normal(faces: Vec<FaceId>, distance: f32) -> Operation {
    Operation::ExtrudeNormalRegion {
        faces,
        params: extrude_normal_region::Params {
            distance,
            taper: 1.,
            segments: 2,
        },
    }
}
fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn difference(a: [f32; 3], b: [f32; 3]) -> [f64; 3] {
    std::array::from_fn(|k| f64::from(a[k]) - f64::from(b[k]))
}
fn check_caps(source: &PolyMesh, output: &PolyMesh, faces: &[FaceId]) {
    let mut mapping = BTreeMap::new();
    for id in faces {
        let old = &source.faces[id];
        let new = &output.faces[id];
        assert_eq!(old.quad_diagonal, new.quad_diagonal);
        assert_eq!(old.corner_uvs, new.corner_uvs);
        assert_eq!(old.material, new.material);
        assert_eq!(old.shading, new.shading);
        assert_eq!(
            source.game_attributes.uv1[id],
            output.game_attributes.uv1[id]
        );
        assert_eq!(
            source.game_attributes.colors[id],
            output.game_attributes.colors[id]
        );
        mapping.extend(
            old.vertices
                .iter()
                .copied()
                .zip(new.vertices.iter().copied()),
        );
    }
    for edge in source.edges.values() {
        if let (Some(&a), Some(&b)) = (
            mapping.get(&edge.vertices[0]),
            mapping.get(&edge.vertices[1]),
        ) {
            let mapped = output
                .edges
                .values()
                .find(|e| e.vertices.contains(&a) && e.vertices.contains(&b))
                .unwrap();
            assert_eq!(mapped.crease, edge.crease);
            assert_eq!(mapped.seam, edge.seam);
        }
    }
    validate(output).unwrap();
}

#[test]
fn mixed_curved_caps_preserve_exact_diagonals_fields_and_signed_translation() {
    let source = fixture();
    let faces = source.faces.keys().copied().collect::<Vec<_>>();
    for distance in [-0.2, 0.2] {
        let planned = plan(&source, &curved(faces.clone(), distance)).unwrap();
        let output = evaluate_reference(&planned).unwrap();
        assert_eq!(planned.output_roles["cap"], faces);
        assert_eq!(planned.output_roles["sides"].len(), 12);
        check_caps(&source, &output, &faces);
        for id in &faces {
            for (&old, &new) in source.faces[id]
                .vertices
                .iter()
                .zip(&output.faces[id].vertices)
            {
                let actual = output.vertices[&new];
                let expected = source.vertices[&old];
                assert_eq!(actual[0], expected[0]);
                assert_eq!(actual[1], expected[1]);
                assert!((actual[2] - expected[2] - distance).abs() < 1e-7);
            }
        }
    }
}

#[test]
fn mixed_normal_caps_use_full_incident_face_vector_areas_once_per_vertex() {
    let source = fixture();
    let faces = source.faces.keys().copied().collect::<Vec<_>>();
    let mut normals = BTreeMap::<VertexId, [f64; 3]>::new();
    for face in source.faces.values() {
        let mut area = [0.; 3];
        for triangle in face_triangles(&source, face).unwrap() {
            let [a, b, c] = triangle.map(|i| source.vertices[&face.vertices[i]]);
            let n = cross(difference(b, a), difference(c, a));
            for k in 0..3 {
                area[k] += n[k];
            }
        }
        for &v in &face.vertices {
            let n = normals.entry(v).or_insert([0.; 3]);
            for k in 0..3 {
                n[k] += area[k];
            }
        }
    }
    for distance in [-0.2, 0.2] {
        let output =
            evaluate_reference(&plan(&source, &normal(faces.clone(), distance)).unwrap()).unwrap();
        check_caps(&source, &output, &faces);
        for id in &faces {
            for (&old, &new) in source.faces[id]
                .vertices
                .iter()
                .zip(&output.faces[id].vertices)
            {
                let n = normals[&old];
                let length = n.iter().map(|v| v * v).sum::<f64>().sqrt();
                for (k, component) in n.iter().enumerate() {
                    let expected = f64::from(source.vertices[&old][k])
                        + f64::from(distance) * component / length;
                    assert!((f64::from(output.vertices[&new][k]) - expected).abs() < 2e-7);
                }
            }
        }
    }
}

#[test]
fn single_triangle_caps_remain_triangles_and_can_be_edited_again() {
    let source = fixture();
    let face = source
        .faces
        .iter()
        .find(|(_, f)| f.vertices.len() == 3)
        .unwrap()
        .0;
    for operation in [curved(vec![*face], 0.2), normal(vec![*face], 0.2)] {
        let first = plan(&source, &operation).unwrap();
        let output = evaluate_reference(&first).unwrap();
        assert_eq!(output.faces[face].vertices.len(), 3);
        assert_eq!(output.faces[face].quad_diagonal, None);
        for operation in [
            curved(first.output_roles["cap"].clone(), 0.1),
            normal(first.output_roles["cap"].clone(), 0.1),
        ] {
            let next = evaluate_reference(&plan(&output, &operation).unwrap()).unwrap();
            assert_eq!(next.faces[face].quad_diagonal, None);
            validate(&next).unwrap();
        }
    }
}

#[test]
fn invalid_mixed_selection_and_zero_offset_reject_without_source_changes() {
    let source = fixture();
    let before = source.clone();
    let faces = source.faces.keys().copied().collect::<Vec<_>>();
    for operation in [
        curved(vec![faces[0], faces[0]], 0.2),
        normal(vec![faces[0], faces[0]], 0.2),
        curved(faces.clone(), 0.),
    ] {
        assert!(plan(&source, &operation).is_err());
        assert_eq!(source, before);
    }
    let disconnected = obj::import_obj(
        "v 0 0 0\nv 1 0 0\nv 0 1 0\nv 3 0 0\nv 4 0 0\nv 3 1 0\nf 1 2 3\nf 4 5 6\n",
        &obj::ImportOptions::default(),
        1,
    )
    .unwrap()
    .mesh;
    let faces = disconnected.faces.keys().copied().collect::<Vec<_>>();
    for operation in [curved(faces.clone(), -0.2), normal(faces, -0.2)] {
        assert!(plan(&disconnected, &operation).is_err());
    }
}

#[test]
fn triangulated_shell_front_supports_both_extrusions_and_continued_cap_editing() {
    let source = fixture();
    let shell = plan(
        &source,
        &Operation::VariableShell {
            faces: source.faces.keys().copied().collect(),
            params: variable_shell::VariableShellParams {
                thickness: 0.05,
                placement: variable_shell::ShellPlacement::Inward,
                weights: vec![],
            },
        },
    )
    .unwrap();
    let shelled = evaluate_reference(&shell).unwrap();
    let front = shell.output_roles["front"].clone();
    assert!(front.iter().all(|id| shelled.faces[id].vertices.len() == 3));
    for operation in [curved(front.clone(), 0.05), normal(front.clone(), 0.05)] {
        let first = plan(&shelled, &operation).unwrap();
        let edited = evaluate_reference(&first).unwrap();
        check_caps(&shelled, &edited, &front);
        let next = plan(&edited, &normal(first.output_roles["cap"].clone(), 0.02)).unwrap();
        validate(&evaluate_reference(&next).unwrap()).unwrap();
    }
}
