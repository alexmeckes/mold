//! Independent checks of the local profile contract, separate from executor parity.
use mesh_model::{quad_profile_graph::Params, *};
use std::collections::BTreeSet;

fn source() -> PolyMesh {
    let mut obj = String::new();
    for y in -3..=3 {
        for x in -3..=3 {
            obj.push_str(&format!("v {x} {y} 0\n"));
        }
    }
    for y in 0..6 {
        for x in 0..6 {
            let a = y * 7 + x + 1;
            obj.push_str(&format!("f {a} {} {} {}\n", a + 1, a + 8, a + 7));
        }
    }
    let mut mesh = obj::import_obj(&obj, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh;
    for (&id, face) in &mut mesh.faces {
        face.material = 7;
        face.corner_uvs = face
            .vertices
            .iter()
            .map(|v| {
                let p = mesh.vertices[v];
                [(p[0] + 4.) / 8., (p[1] + 4.) / 8.]
            })
            .collect();
        mesh.game_attributes.uv1.insert(
            id,
            face.vertices
                .iter()
                .map(|v| {
                    let p = mesh.vertices[v];
                    [(p[0] + p[1] + 8.) / 16., (p[0] - p[1] + 8.) / 16.]
                })
                .collect(),
        );
        mesh.game_attributes.colors.insert(
            id,
            face.vertices
                .iter()
                .map(|v| {
                    let p = mesh.vertices[v];
                    [(p[0] + 4.) / 8., (p[1] + 4.) / 8., 0.25, 1.]
                })
                .collect(),
        );
    }
    mesh
}
fn operation(mesh: &PolyMesh) -> Operation {
    let center = *mesh
        .vertices
        .iter()
        .find(|(_, p)| **p == [0., 0., 0.])
        .unwrap()
        .0;
    Operation::QuadProfileGraph {
        faces: mesh
            .faces
            .iter()
            .filter(|(_, f)| {
                f.vertices.iter().all(|v| {
                    let p = mesh.vertices[v];
                    p[0].abs() <= 2. && p[1].abs() <= 2.
                })
            })
            .map(|(id, _)| *id)
            .collect(),
        edges: mesh
            .edges
            .iter()
            .filter(|(_, e)| e.vertices.contains(&center))
            .map(|(id, _)| *id)
            .collect(),
        params: Params {
            width: 0.25,
            floor_width: 0.125,
            depth: -0.125,
            support: vec![0.25, 0.75],
            max_displacement: 0.25,
        },
    }
}
fn output(mesh: &PolyMesh, op: &Operation) -> (PolyMesh, OperationPlan) {
    let p = plan(mesh, op).unwrap();
    let out = evaluate_reference(&p).unwrap();
    validate(&out).unwrap();
    (out, p)
}
#[test]
fn affine_fields_and_every_outside_entity_survive_local_replacement() {
    let mut mesh = source();
    let op = operation(&mesh);
    let Operation::QuadProfileGraph { ref faces, .. } = op else {
        unreachable!()
    };
    let patch = faces.iter().copied().collect::<BTreeSet<_>>();
    // A marked source edge outside the patch must retain both its ID and policy.
    let marked = *mesh
        .edges
        .iter()
        .find(|(_, e)| e.vertices.iter().all(|v| mesh.vertices[v][0] == 3.))
        .unwrap()
        .0;
    mesh.edges.get_mut(&marked).unwrap().seam = true;
    mesh.edges.get_mut(&marked).unwrap().crease = 1.;
    let (out, p) = output(&mesh, &op);
    for (id, face) in &mesh.faces {
        if patch.contains(id) {
            continue;
        }
        assert_eq!(out.faces.get(id), Some(face));
        assert_eq!(
            out.game_attributes.uv1.get(id),
            mesh.game_attributes.uv1.get(id)
        );
        assert_eq!(
            out.game_attributes.colors.get(id),
            mesh.game_attributes.colors.get(id)
        );
        for v in &face.vertices {
            assert_eq!(out.vertices.get(v), mesh.vertices.get(v));
        }
        for i in 0..4 {
            let a = face.vertices[i];
            let b = face.vertices[(i + 1) % 4];
            let (eid, e) = mesh
                .edges
                .iter()
                .find(|(_, e)| e.vertices.contains(&a) && e.vertices.contains(&b))
                .unwrap();
            assert_eq!(out.edges.get(eid), Some(e));
        }
    }
    for id in &p.output_roles["faces"] {
        let f = &out.faces[id];
        assert_eq!(f.material, 7);
        for (i, v) in f.vertices.iter().enumerate() {
            let q = out.vertices[v];
            let uv = [(q[0] + 4.) / 8., (q[1] + 4.) / 8.];
            let uv1 = [(q[0] + q[1] + 8.) / 16., (q[0] - q[1] + 8.) / 16.];
            for k in 0..2 {
                assert!((f.corner_uvs[i][k] - uv[k]).abs() < 2e-7);
                assert!((out.game_attributes.uv1[id][i][k] - uv1[k]).abs() < 2e-7);
                assert!((out.game_attributes.colors[id][i][k] - uv[k]).abs() < 2e-7);
            }
        }
    }
}
#[test]
fn exact_profile_controls_on_translated_rotated_plane() {
    let mesh = source();
    let op = operation(&mesh);
    let (baseline, p) = output(&mesh, &op);
    let mut rotated = mesh.clone();
    // Proper cyclic rotation plus translation; source normal becomes +X.
    for v in rotated.vertices.values_mut() {
        *v = [v[2] + 8., v[0] - 4., v[1] + 2.];
    }
    let (out, q) = output(&rotated, &op);
    assert_eq!(p.output_roles, q.output_roles);
    assert_eq!(baseline.faces, out.faces);
    for (id, v) in &baseline.vertices {
        let expected = [v[2] + 8., v[0] - 4., v[1] + 2.];
        for (a, b) in out.vertices[id].iter().zip(expected) {
            assert!((*a - b).abs() < 1e-6);
        }
    }
    for (ring, expected) in [(0, -0.125), (1, -0.09375), (2, -0.03125), (3, 0.)] {
        let vertices = &q.vertex_roles[&format!("profile_{ring}")];
        assert!(!vertices.is_empty());
        assert!(
            vertices
                .iter()
                .all(|v| (out.vertices[v][0] - 8. - expected).abs() < 1e-6)
        );
    }
}
#[test]
fn invalid_controls_and_retiring_marks_reject_without_source_mutation() {
    let mut mesh = source();
    let op = operation(&mesh);
    for variant in 0..6 {
        let mut invalid = op.clone();
        let Operation::QuadProfileGraph {
            params,
            faces,
            edges,
        } = &mut invalid
        else {
            unreachable!()
        };
        match variant {
            0 => params.floor_width = params.width,
            1 => params.depth = 0.,
            2 => params.support = vec![0.75, 0.25],
            3 => params.depth = params.max_displacement * 2.,
            4 => faces.push(faces[0]),
            _ => edges.push(edges[0]),
        }
        let before = mesh.clone();
        assert!(plan(&mesh, &invalid).is_err());
        assert_eq!(mesh, before);
    }
    let Operation::QuadProfileGraph { edges, .. } = &op else {
        unreachable!()
    };
    mesh.edges.get_mut(&edges[0]).unwrap().seam = true;
    assert!(plan(&mesh, &op).unwrap_err().to_string().contains("marked"));
}

#[test]
fn sampled_deformations_preserve_corner_fields_and_topology() {
    let mut mesh = source();
    for p in mesh.vertices.values_mut() {
        *p = [p[0], 0., p[1]];
    }
    for f in mesh.faces.values_mut() {
        f.quad_diagonal = Some(QuadDiagonal::ZeroTwo);
    }
    let vertices = mesh.vertices.keys().copied().collect::<Vec<_>>();
    for deformation in [
        deform::Deformation::Bend {
            origin: [0., 0., 0.],
            length: 6.,
            angle_degrees: 35.,
        },
        deform::Deformation::Twist {
            origin: [0., 0., 0.],
            length: 6.,
            angle_degrees: 25.,
        },
        deform::Deformation::Taper {
            origin: [0., 0., 0.],
            length: 6.,
            factor: 0.8,
        },
    ] {
        let (result, _) = output(
            &mesh,
            &Operation::Deform {
                vertices: vertices.clone(),
                deformation,
            },
        );
        assert_eq!(result.faces, mesh.faces);
        assert_eq!(result.edges, mesh.edges);
        assert_eq!(result.game_attributes, mesh.game_attributes);
        assert_ne!(result.vertices, mesh.vertices);
    }
    let before = mesh.clone();
    assert!(
        plan(
            &mesh,
            &Operation::Deform {
                vertices,
                deformation: deform::Deformation::Bend {
                    origin: [0., 0., 0.],
                    length: 6.,
                    angle_degrees: 181.
                }
            }
        )
        .is_err()
    );
    assert_eq!(mesh, before);
}
