//! Actual-adapter recipe checks; independent geometric checks accompany equality.
use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
use mesh_model::*;
use std::collections::BTreeMap;

fn fixture() -> (PolyMesh, Vec<FaceId>, Vec<EdgeId>, VertexId) {
    let mut text = String::new();
    for y in -10..=10 {
        for x in -10..=10 {
            text.push_str(&format!("v {x} {y} 0\n"));
        }
    }
    for y in 0..20 {
        for x in 0..20 {
            let a = y * 21 + x + 1;
            text.push_str(&format!("f {a} {} {} {}\n", a + 1, a + 22, a + 21));
        }
    }
    let mesh = obj::import_obj(&text, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh;
    let faces = mesh
        .faces
        .iter()
        .filter(|(_, f)| {
            f.vertices.iter().all(|v| {
                let p = mesh.vertices[v];
                p[0].abs() <= 7. && p[1].abs() <= 7.
            })
        })
        .map(|(id, _)| *id)
        .collect();
    let edges = mesh
        .edges
        .iter()
        .filter(|(_, e)| {
            e.vertices.iter().all(|v| {
                let p = mesh.vertices[v];
                (p[1] == 0. && p[0] >= -2. && p[0] <= 2.)
                    || (p[0] == -1. && p[1] >= 0. && p[1] <= 1.)
                    || (p[0] == 1. && p[1] >= -1. && p[1] <= 0.)
                    || (p[0] == 2. && p[1] >= 0. && p[1] <= 1.)
            })
        })
        .map(|(id, _)| *id)
        .collect::<Vec<_>>();
    assert_eq!(edges.len(), 7);
    let tip = *mesh
        .vertices
        .iter()
        .find(|(_, p)| **p == [-2., 0., 0.])
        .unwrap()
        .0;
    (mesh, faces, edges, tip)
}

#[test]
fn actual_gpu_connected_two_junction_turning_network_with_variable_station() {
    let ctx = GpuContext::new().unwrap();
    eprintln!(
        "connected profile network actual adapter: {:?}",
        ctx.adapter_info()
    );
    let executor = GpuModelExecutor::new(&ctx).unwrap();
    let (source, faces, edges, tip) = fixture();
    use mesh_model::quad_profile_network::{Cap, Params, Station};
    for cap in [
        Cap::Square,
        Cap::Chamfer,
        Cap::Rounded { segments: 2 },
        Cap::Taper { length: 0.25 },
    ] {
        let operation = Operation::QuadProfileNetwork {
            faces: faces.clone(),
            edges: edges.clone(),
            params: Params {
                width: 0.25,
                floor_width: 0.125,
                depth: -0.0625,
                support: vec![],
                max_displacement: 0.25,
                cap: cap.clone(),
                stations: vec![Station {
                    vertex: tip,
                    width: 0.21875,
                    floor_width: 0.09375,
                    depth: -0.03125,
                }],
            },
        };
        eprintln!("cap {:?}", cap);
        let recipe = plan(&source, &operation).unwrap();
        let reference = evaluate_reference(&recipe).unwrap();
        let actual = executor
            .evaluate(&ctx, &recipe)
            .unwrap()
            .finish(&ctx)
            .unwrap();
        assert_eq!(actual.mesh(), &reference);
        assert!(actual.stats().constructed_vertices > 0);
        validate(&reference).unwrap();
        let floor = &recipe.output_roles["floor"];
        let mut floor_owners: BTreeMap<[VertexId; 2], Vec<FaceId>> = BTreeMap::new();
        let mut neighbors: BTreeMap<FaceId, Vec<FaceId>> =
            floor.iter().map(|id| (*id, vec![])).collect();
        for id in floor {
            let face = &reference.faces[id];
            for i in 0..4 {
                let a = reference.vertices[&face.vertices[i]];
                let b = reference.vertices[&face.vertices[(i + 1) % 4]];
                let c = reference.vertices[&face.vertices[(i + 2) % 4]];
                let turn = (b[0] - a[0]) as f64 * (c[1] - b[1]) as f64
                    - (b[1] - a[1]) as f64 * (c[0] - b[0]) as f64;
                assert!(turn >= -1e-9, "concave independently projected floor quad");
                let mut pair = [face.vertices[i], face.vertices[(i + 1) % 4]];
                pair.sort();
                floor_owners.entry(pair).or_default().push(*id);
            }
        }
        for owners in floor_owners.values() {
            assert!(owners.len() <= 2);
            if owners.len() == 2 {
                neighbors.get_mut(&owners[0]).unwrap().push(owners[1]);
                neighbors.get_mut(&owners[1]).unwrap().push(owners[0]);
            }
        }
        let mut seen = std::collections::BTreeSet::new();
        let mut pending = vec![floor[0]];
        while let Some(id) = pending.pop() {
            if seen.insert(id) {
                pending.extend(&neighbors[&id]);
            }
        }
        assert_eq!(seen.len(), floor.len(), "floor must be one shared patch");

        let expected_x = if matches!(cap, Cap::Taper { .. }) {
            -2.25
        } else {
            -2.09375
        };
        let expected_z = if matches!(cap, Cap::Taper { .. }) {
            0.
        } else {
            -0.03125
        };
        assert!(
            recipe.output_roles["floor"]
                .iter()
                .flat_map(|id| &reference.faces[id].vertices)
                .any(|v| {
                    let p = reference.vertices[v];
                    (p[0] - expected_x).abs() < 1e-6 && (p[2] - expected_z).abs() < 1e-6
                }),
            "missing independently expected cap extent"
        );
        if !matches!(cap, Cap::Square) {
            for side in [-1., 1.] {
                assert!(reference.vertices.values().any(|p| (p[0] + 2.).abs() < 1e-6
                    && (p[1] - side * 0.09375).abs() < 1e-6
                    && (p[2] + 0.03125).abs() < 1e-6));
            }
        }

        assert_eq!(
            reference.vertices.len() as isize - reference.edges.len() as isize
                + reference.faces.len() as isize,
            1
        );
        let mut incidence = BTreeMap::new();
        for face in reference.faces.values() {
            assert_eq!(face.vertices.len(), 4);
            for i in 0..4 {
                let mut pair = [face.vertices[i], face.vertices[(i + 1) % 4]];
                pair.sort();
                *incidence.entry(pair).or_insert(0) += 1;
            }
        }
        assert!(incidence.values().all(|n| *n == 1 || *n == 2));
        assert_eq!(incidence.values().filter(|n| **n == 1).count(), 80);
        assert!(
            reference
                .vertices
                .values()
                .any(|p| (p[2] + 0.0625).abs() < 1e-6)
        );
        assert!(
            reference
                .vertices
                .values()
                .all(|p| p[2] >= -0.062501 && p[2] <= 0.000001)
        );
        // Every original outside face and its positions remain exact.
        for (id, face) in source
            .faces
            .iter()
            .filter(|(_, f)| f.vertices.iter().all(|v| source.vertices[v][0] >= 9.))
        {
            assert_eq!(reference.faces.get(id), Some(face));
            for v in &face.vertices {
                assert_eq!(reference.vertices.get(v), source.vertices.get(v));
            }
        }
    }
}

#[test]
fn actual_gpu_taper_on_nonuniform_patch_retains_true_boundary_stations() {
    let mut text = String::new();
    for y in [-4.875, -3.875, -2.875, -1.875, -1.25] {
        for x in [-1.5, -0.75, 0., 0.75, 1.5] {
            text.push_str(&format!("v {x} {y} 0\n"));
        }
    }
    for y in 0..4 {
        for x in 0..4 {
            let a = y * 5 + x + 1;
            text.push_str(&format!("f {a} {} {} {}\n", a + 1, a + 6, a + 5));
        }
    }
    let source = obj::import_obj(&text, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh;
    let edge = *source
        .edges
        .iter()
        .find(|(_, e)| {
            e.vertices.iter().all(|v| {
                let p = source.vertices[v];
                p[0] == 0. && (p[1] == -2.875 || p[1] == -1.875)
            })
        })
        .unwrap()
        .0;
    let operation = Operation::QuadProfileNetwork {
        faces: source.faces.keys().copied().collect(),
        edges: vec![edge],
        params: quad_profile_network::Params {
            width: 0.3125,
            floor_width: 0.25,
            depth: 0.03125,
            support: vec![],
            max_displacement: 0.25,
            stations: vec![],
            cap: quad_profile_network::Cap::Taper { length: 0.125 },
        },
    };
    let mut insufficient = source.clone();
    for p in insufficient.vertices.values_mut() {
        if p[1] == -1.25 {
            p[1] = -1.5;
        }
    }
    assert!(
        plan(&insufficient, &operation).is_err(),
        "outer taper must fit the actual collar"
    );
    let recipe = plan(&source, &operation).unwrap();
    let reference = evaluate_reference(&recipe).unwrap();
    let ctx = GpuContext::new().unwrap();
    eprintln!(
        "nonuniform profile actual adapter: {:?}",
        ctx.adapter_info()
    );
    let executor = GpuModelExecutor::new(&ctx).unwrap();
    let actual = executor
        .evaluate(&ctx, &recipe)
        .unwrap()
        .finish(&ctx)
        .unwrap();
    assert_eq!(actual.mesh(), &reference);
    assert!(actual.stats().constructed_vertices > 0);
    validate(&reference).unwrap();
    for (id, p) in &source.vertices {
        if p[0] == -1.5 || p[0] == 1.5 || p[1] == -4.875 || p[1] == -1.25 {
            assert_eq!(reference.vertices.get(id), Some(p));
        }
    }
}
