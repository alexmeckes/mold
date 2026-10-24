//! Actual GPU recipe materialization; geometry expectations remain independent
//! of CPU/GPU agreement because both executors consume the same CPU plan.
use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
use mesh_model::*;

fn import(text: &str) -> PolyMesh {
    let mut mesh = obj::import_obj(text, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh;
    for face in mesh.faces.values_mut() {
        face.quad_diagonal = Some(QuadDiagonal::ZeroTwo);
    }
    mesh
}
fn fields(mesh: &mut PolyMesh) {
    for (&id, face) in &mut mesh.faces {
        face.material = 7;
        face.shading = FaceShading::Smooth;
        face.corner_uvs = face
            .vertices
            .iter()
            .map(|v| [mesh.vertices[v][0], mesh.vertices[v][1]])
            .collect();
        mesh.game_attributes.uv1.insert(
            id,
            face.corner_uvs
                .iter()
                .map(|p| p.map(|x| x * 0.25))
                .collect(),
        );
        mesh.game_attributes.colors.insert(
            id,
            face.corner_uvs
                .iter()
                .map(|p| [0.2 + 0.05 * p[0], 0.2 + 0.05 * p[1], 0.5, 1.])
                .collect(),
        );
    }
}
fn compare(
    context: &GpuContext,
    executor: &GpuModelExecutor,
    source: &PolyMesh,
    operation: Operation,
) -> (OperationPlan, PolyMesh) {
    let operation = plan(source, &operation).unwrap();
    let expected = evaluate_reference(&operation).unwrap();
    let actual = executor
        .evaluate(context, &operation)
        .unwrap()
        .finish(context)
        .unwrap();
    assert!(actual.stats().constructed_vertices > 0);
    assert!(actual.stats().constructed_faces > 0);
    assert_eq!(actual.mesh(), &expected);
    validate(actual.mesh()).unwrap();
    // Provenance is CPU-owned plan metadata. Check that every mapping remains
    // applicable to the actual GPU publication and the original source.
    for (face, parents) in &operation.provenance {
        assert!(actual.mesh().faces.contains_key(face));
        assert!(!parents.is_empty());
        assert!(parents.iter().all(|id| source.faces.contains_key(id)));
    }
    for ids in operation.output_roles.values() {
        assert!(ids.iter().all(|id| actual.mesh().faces.contains_key(id)));
    }
    for ids in operation.edge_roles.values() {
        assert!(ids.iter().all(|id| actual.mesh().edges.contains_key(id)));
    }
    for ids in operation.vertex_roles.values() {
        assert!(ids.iter().all(|id| actual.mesh().vertices.contains_key(id)));
    }
    (operation, actual.mesh().clone())
}
fn actual_executor() -> (GpuContext, GpuModelExecutor) {
    let context = GpuContext::new().expect("actual GPU adapter required; no reference fallback");
    let executor = GpuModelExecutor::new(&context).unwrap();
    eprintln!(
        "curved modeling actual GPU adapter: {:?}; executor: {}",
        context.adapter_info(),
        executor.backend_name()
    );
    (context, executor)
}
#[test]
fn actual_gpu_insets_concave_region_and_strongly_curved_source_with_fields() {
    let (context, executor) = actual_executor();
    let mut concave = import(
        "v 0 0 0\nv 1 0 0\nv 2 0 0\nv 0 1 0\nv 1 1 0\nv 2 1 0\nv 0 2 0\nv 1 2 0\nv 2 2 0\nf 1 2 5 4\nf 2 3 6 5\nf 4 5 8 7\nf 5 6 9 8\n",
    );
    fields(&mut concave);
    let faces = concave.faces.keys().copied().collect::<Vec<_>>();
    let (operation, mesh) = compare(
        &context,
        &executor,
        &concave,
        Operation::InsetSurfaceRegion {
            faces: faces[..3].to_vec(),
            params: inset_surface_region::Params {
                rings: vec![inset_surface_region::Ring {
                    width: 0.1,
                    depth: -0.05,
                }],
            },
        },
    );
    assert_eq!(operation.output_roles["cap"].len(), 3);
    assert_eq!(operation.output_roles["band"].len(), 8);
    assert_eq!(mesh.faces[&faces[3]], concave.faces[&faces[3]]);
    assert_eq!(
        mesh.game_attributes.uv1[&faces[3]],
        concave.game_attributes.uv1[&faces[3]]
    );
    assert_eq!(
        mesh.game_attributes.colors[&faces[3]],
        concave.game_attributes.colors[&faces[3]]
    );
    let area: f64 = operation.output_roles["cap"]
        .iter()
        .map(|id| {
            let f = &mesh.faces[id];
            (0..4)
                .map(|i| {
                    let a = mesh.vertices[&f.vertices[i]].map(f64::from);
                    let b = mesh.vertices[&f.vertices[(i + 1) % 4]].map(f64::from);
                    (a[0] * b[1] - b[0] * a[1]) * 0.5
                })
                .sum::<f64>()
        })
        .sum();
    assert!((area - 2.24).abs() < 1e-6);
    for id in &operation.output_roles["faces"] {
        assert_eq!(operation.provenance[id], faces[..3]);
        let f = &mesh.faces[id];
        for (i, v) in f.vertices.iter().enumerate() {
            assert!((f.corner_uvs[i][0] - mesh.vertices[v][0]).abs() < 1e-6);
            assert!((f.corner_uvs[i][1] - mesh.vertices[v][1]).abs() < 1e-6);
            assert!((mesh.game_attributes.uv1[id][i][0] - mesh.vertices[v][0] * 0.25).abs() < 1e-6);
        }
    }
    let mut text = String::new();
    for height in [0., 2.] {
        for i in 0..=6 {
            let theta = (i as f64 * 40.).to_radians();
            text.push_str(&format!(
                "v {} {} {height}\n",
                2. * theta.cos(),
                2. * theta.sin()
            ));
        }
    }
    for i in 0..6 {
        let a = i + 1;
        text.push_str(&format!("f {a} {} {} {}\n", a + 1, a + 8, a + 7));
    }
    let mut cylinder = import(&text);
    fields(&mut cylinder);
    let (operation, mesh) = compare(
        &context,
        &executor,
        &cylinder,
        Operation::InsetSurfaceRegion {
            faces: cylinder.faces.keys().copied().collect(),
            params: inset_surface_region::Params {
                rings: vec![inset_surface_region::Ring {
                    width: 0.1,
                    depth: -0.05,
                }],
            },
        },
    );
    assert_eq!(operation.output_roles["cap"].len(), 6);
    for degrees in [40_f64, 80., 120., 160., 200.] {
        let theta = degrees.to_radians();
        let expected = [1.95 * theta.cos(), 1.95 * theta.sin(), 0.1];
        assert!(operation.vertex_roles["inner"].iter().any(|v| {
            (0..3).all(|k| (f64::from(mesh.vertices[v][k]) - expected[k]).abs() < 2e-6)
        }));
    }
    for id in &operation.output_roles["faces"] {
        assert_eq!(mesh.faces[id].material, 7);
        assert_eq!(mesh.faces[id].shading, FaceShading::Smooth);
        assert!(mesh.game_attributes.uv1.contains_key(id));
        assert!(mesh.game_attributes.colors.contains_key(id));
    }
}
fn wedge(curved: bool) -> (PolyMesh, Vec<EdgeId>) {
    let mut text = String::new();
    for y in 0..5 {
        for x in [-2., 0., 2.] {
            text.push_str(&format!("v {x} {y} 0\n"));
        }
    }
    for y in 0..4 {
        for x in 0..2 {
            let a = y * 3 + x + 1;
            text.push_str(&format!("f {a} {} {} {}\n", a + 1, a + 4, a + 3));
        }
    }
    let mut source = import(&text);
    for p in source.vertices.values_mut() {
        p[2] = -p[0].abs()
            + if curved {
                0.04 * p[1] * p[1] + 0.03 * p[0] * p[1]
            } else {
                0.
            };
    }
    fields(&mut source);
    let edges = source
        .edges
        .iter()
        .filter_map(|(&id, e)| {
            e.vertices
                .iter()
                .all(|v| source.vertices[v][0] == 0.)
                .then_some(id)
        })
        .collect();
    (source, edges)
}
#[test]
fn actual_gpu_bevels_valence_four_quad_chain_and_warped_collar_with_fields() {
    let (context, executor) = actual_executor();
    let profile = vec![
        [1., 0.],
        [0.5625, 0.0625],
        [0.25, 0.25],
        [0.0625, 0.5625],
        [0., 1.],
    ];
    for curved in [false, true] {
        let (source, mut edges) = wedge(curved);
        if curved {
            edges.retain(|e| {
                source.edges[e]
                    .vertices
                    .iter()
                    .all(|v| source.vertices[v][1] >= 1.)
            });
        }
        let (operation, mesh) = compare(
            &context,
            &executor,
            &source,
            Operation::BevelQuadChain {
                edges,
                params: quad_chain_bevel::Params {
                    width: 0.25,
                    profile: profile.clone(),
                },
            },
        );
        for tip in &operation.vertex_roles["tips"] {
            assert_eq!(mesh.vertices[tip], source.vertices[tip]);
        }
        for (&id, old) in &source.faces {
            if let Some(face) = mesh.faces.get(&id) {
                assert_eq!(face, old);
                assert_eq!(
                    mesh.game_attributes.uv1[&id],
                    source.game_attributes.uv1[&id]
                );
                assert_eq!(
                    mesh.game_attributes.colors[&id],
                    source.game_attributes.colors[&id]
                );
            }
        }
        for id in &operation.output_roles["faces"] {
            assert_eq!(mesh.faces[id].material, 7);
            assert_eq!(mesh.faces[id].shading, FaceShading::Smooth);
            assert!(mesh.game_attributes.uv1.contains_key(id));
            assert!(mesh.game_attributes.colors.contains_key(id));
        }
        if !curved {
            // Independent physical setback / authored cross-section positions.
            let setback = 0.25 / 2_f64.sqrt();
            assert_eq!(operation.output_roles["bevel"].len(), 16);
            for (j, weights) in profile.iter().enumerate() {
                for (station, v) in operation.vertex_roles[&format!("profile_{j}")]
                    .iter()
                    .enumerate()
                {
                    let taper = if station == 0 || station == 4 { 0. } else { 1. };
                    let expected = [
                        (weights[1] - weights[0]) * setback * taper,
                        station as f64,
                        -(weights[0] + weights[1]) * setback * taper,
                    ];
                    for (k, coordinate) in expected.iter().enumerate() {
                        assert!((f64::from(mesh.vertices[v][k]) - coordinate).abs() < 1e-7);
                    }
                }
            }
        }
    }
}
