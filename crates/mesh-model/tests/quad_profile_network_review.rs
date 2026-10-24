//! Independent review checks for local fields, source identity, and failure safety.
use mesh_model::{
    quad_profile_network::{Cap, Params},
    *,
};

fn fixture() -> (PolyMesh, Operation) {
    let mut text = String::new();
    for y in -5..=5 {
        for x in -5..=5 {
            text.push_str(&format!("v {x} {y} 0\n"));
        }
    }
    for y in 0..10 {
        for x in 0..10 {
            let a = y * 11 + x + 1;
            text.push_str(&format!("f {a} {} {} {}\n", a + 1, a + 12, a + 11));
        }
    }
    let mut mesh = obj::import_obj(&text, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh;
    for (id, face) in &mut mesh.faces {
        face.material = 7;
        face.corner_uvs = face
            .vertices
            .iter()
            .map(|v| {
                let p = mesh.vertices[v];
                [(p[0] + 5.) / 16., (p[1] + 5.) / 16.]
            })
            .collect();
        mesh.game_attributes.uv1.insert(
            *id,
            face.vertices
                .iter()
                .map(|v| {
                    let p = mesh.vertices[v];
                    [(p[0] + 5.) / 32., (p[1] + 5.) / 32.]
                })
                .collect(),
        );
        mesh.game_attributes.colors.insert(
            *id,
            face.vertices
                .iter()
                .map(|v| {
                    let p = mesh.vertices[v];
                    [(p[0] + 5.) / 16., (p[1] + 5.) / 16., 0.25, 1.]
                })
                .collect(),
        );
    }
    let center = *mesh
        .vertices
        .iter()
        .find(|(_, p)| **p == [0., 0., 0.])
        .unwrap()
        .0;
    let edges = mesh
        .edges
        .iter()
        .filter(|(_, e)| e.vertices.contains(&center))
        .take(3)
        .map(|(id, _)| *id)
        .collect();
    let faces = mesh
        .faces
        .iter()
        .filter(|(_, f)| {
            f.vertices
                .iter()
                .all(|v| mesh.vertices[v][0].abs() <= 4. && mesh.vertices[v][1].abs() <= 4.)
        })
        .map(|(id, _)| *id)
        .collect();
    let operation = Operation::QuadProfileNetwork {
        faces,
        edges,
        params: Params {
            width: 0.25,
            floor_width: 0.125,
            depth: -0.0625,
            support: vec![],
            max_displacement: 0.125,
            stations: vec![],
            cap: Cap::Square,
        },
    };
    (mesh, operation)
}

#[test]
fn network_preserves_all_outside_records_and_interpolates_coherent_fields() {
    let (mut source, op) = fixture();
    let Operation::QuadProfileNetwork { faces, .. } = &op else {
        unreachable!()
    };
    // Mark only edges belonging to untouched outer faces. These policies must survive.
    for edge in source.edges.values_mut() {
        if edge
            .vertices
            .iter()
            .any(|v| source.vertices[v][0].abs() > 4. || source.vertices[v][1].abs() > 4.)
        {
            edge.seam = true;
            edge.crease = 1.;
        }
    }
    let before = source.clone();
    let recipe = plan(&source, &op).unwrap();
    let result = evaluate_reference(&recipe).unwrap();
    assert_eq!(source, before);
    let outside = source
        .faces
        .iter()
        .filter(|(id, _)| !faces.contains(id))
        .collect::<Vec<_>>();
    assert_eq!(outside.len(), 36);
    for (id, face) in outside {
        assert_eq!(result.faces.get(id), Some(face));
        assert_eq!(
            result.game_attributes.uv1.get(id),
            source.game_attributes.uv1.get(id)
        );
        assert_eq!(
            result.game_attributes.colors.get(id),
            source.game_attributes.colors.get(id)
        );
        for v in &face.vertices {
            assert_eq!(result.vertices.get(v), source.vertices.get(v));
        }
        for (edge_id, edge) in source
            .edges
            .iter()
            .filter(|(_, e)| e.vertices.iter().all(|v| face.vertices.contains(v)))
        {
            assert_eq!(result.edges.get(edge_id), Some(edge));
        }
    }
    for id in &recipe.output_roles["faces"] {
        let face = &result.faces[id];
        assert_eq!(face.material, 7);
        assert_eq!(face.vertices.len(), 4);
        for (i, v) in face.vertices.iter().enumerate() {
            let p = result.vertices[v];
            let expected = [(p[0] + 5.) / 16., (p[1] + 5.) / 16.];
            for (actual, expected) in face.corner_uvs[i].into_iter().zip(expected) {
                assert!((actual - expected).abs() < 2e-6);
            }
            for (actual, expected) in result.game_attributes.uv1[id][i]
                .into_iter()
                .zip(expected.map(|x| x / 2.))
            {
                assert!((actual - expected).abs() < 2e-6);
            }
            for (actual, expected) in result.game_attributes.colors[id][i].into_iter().zip([
                expected[0],
                expected[1],
                0.25,
                1.,
            ]) {
                assert!((actual - expected).abs() < 2e-6);
            }
        }
    }
    validate(&result).unwrap();
}

#[test]
fn network_rejects_retired_marks_and_discontinuous_fields_without_mutation() {
    let (source, op) = fixture();
    let Operation::QuadProfileNetwork { faces, edges, .. } = &op else {
        unreachable!()
    };
    let mut marked = source.clone();
    marked.edges.get_mut(&edges[0]).unwrap().seam = true;
    let before = marked.clone();
    assert!(plan(&marked, &op).is_err());
    assert_eq!(marked, before);
    for channel in 0..3 {
        let mut broken = source.clone();
        let center = *source
            .vertices
            .iter()
            .find(|(_, p)| **p == [0., 0., 0.])
            .unwrap()
            .0;
        let id = *faces
            .iter()
            .find(|id| source.faces[id].vertices.contains(&center))
            .unwrap();
        let corner = source.faces[&id]
            .vertices
            .iter()
            .position(|v| *v == center)
            .unwrap();
        match channel {
            0 => broken.faces.get_mut(&id).unwrap().corner_uvs[corner][0] += 0.01,
            1 => broken.game_attributes.uv1.get_mut(&id).unwrap()[corner][0] += 0.01,
            _ => broken.game_attributes.colors.get_mut(&id).unwrap()[corner][0] += 0.01,
        }
        let before = broken.clone();
        assert!(plan(&broken, &op).is_err());
        assert_eq!(broken, before);
    }
}

#[test]
fn network_rejects_invalid_controls_graphs_and_station_membership() {
    let (source, operation) = fixture();
    for case in 0..15 {
        let mut bad = operation.clone();
        let Operation::QuadProfileNetwork {
            faces,
            edges,
            params,
        } = &mut bad
        else {
            unreachable!()
        };
        match case {
            0 => params.width = params.floor_width,
            1 => params.floor_width = 0.,
            2 => params.depth = f64::NAN,
            3 => params.depth = 0.,
            4 => params.max_displacement = 0.001,
            5 => params.support = vec![0.5, 0.5],
            6 => params.support = vec![1.],
            7 => params.cap = Cap::Rounded { segments: 9 },
            8 => params.cap = Cap::Taper { length: -1. },
            9 => faces.push(faces[0]),
            10 => edges.push(edges[0]),
            11 => params
                .stations
                .push(mesh_model::quad_profile_network::Station {
                    vertex: *source.vertices.keys().next().unwrap(),
                    width: 0.25,
                    floor_width: 0.125,
                    depth: -0.0625,
                }),
            12 => {
                let vertex = source.edges[&edges[0]].vertices[0];
                let station = mesh_model::quad_profile_network::Station {
                    vertex,
                    width: 0.25,
                    floor_width: 0.125,
                    depth: -0.0625,
                };
                params.stations = vec![station.clone(), station];
            }
            13 => {
                // Four edges of an actual interior source quad form a cycle.
                let face = source
                    .faces
                    .values()
                    .find(|f| {
                        f.vertices.iter().all(|v| {
                            let p = source.vertices[v];
                            p[0] >= 0. && p[0] <= 1. && p[1] >= 0. && p[1] <= 1.
                        })
                    })
                    .unwrap();
                *edges = source
                    .edges
                    .iter()
                    .filter(|(_, e)| e.vertices.iter().all(|v| face.vertices.contains(v)))
                    .map(|(id, _)| *id)
                    .collect();
                assert_eq!(edges.len(), 4);
            }
            _ => {
                // Two disjoint internal edges cannot constitute one tree.
                let a = *source
                    .edges
                    .iter()
                    .find(|(_, e)| {
                        e.vertices.iter().all(|v| {
                            let p = source.vertices[v];
                            p[1] == 0. && p[0] >= -2. && p[0] <= -1.
                        })
                    })
                    .unwrap()
                    .0;
                let b = *source
                    .edges
                    .iter()
                    .find(|(_, e)| {
                        e.vertices.iter().all(|v| {
                            let p = source.vertices[v];
                            p[1] == 0. && p[0] >= 1. && p[0] <= 2.
                        })
                    })
                    .unwrap()
                    .0;
                *edges = vec![a, b];
            }
        }
        assert!(plan(&source, &bad).is_err(), "invalid case {case} accepted");
    }
}
