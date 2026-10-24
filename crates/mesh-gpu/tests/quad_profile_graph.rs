//! Actual-adapter acceptance for explicit profile graph construction.
use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
use mesh_model::*;
use std::collections::{BTreeMap, BTreeSet};

fn grid() -> PolyMesh {
    let mut text = String::new();
    for y in -4..=4 {
        for x in -4..=4 {
            text.push_str(&format!("v {x} {y} 0\n"));
        }
    }
    for y in 0..8 {
        for x in 0..8 {
            let a = y * 9 + x + 1;
            text.push_str(&format!("f {a} {} {} {}\n", a + 1, a + 10, a + 9));
        }
    }
    let mut mesh = obj::import_obj(&text, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh;
    for (&id, face) in &mut mesh.faces {
        face.material = 3;
        face.corner_uvs = face
            .vertices
            .iter()
            .map(|v| {
                let p = mesh.vertices[v];
                [p[0] / 8. + 0.5, p[1] / 8. + 0.5]
            })
            .collect();
        mesh.game_attributes.uv1.insert(
            id,
            face.corner_uvs
                .iter()
                .map(|p| [p[0] * 0.5, p[1] * 0.5])
                .collect(),
        );
        mesh.game_attributes.colors.insert(
            id,
            face.vertices
                .iter()
                .map(|v| {
                    let p = mesh.vertices[v];
                    [0.2 + 0.025 * p[0], 0.4 + 0.025 * p[1], 0.6, 1.]
                })
                .collect(),
        );
    }
    for edge in mesh.edges.values_mut() {
        if edge.vertices.iter().all(|v| mesh.vertices[v][0] <= -3.) {
            edge.seam = true;
        }
    }
    mesh
}

fn execute(
    ctx: &GpuContext,
    executor: &GpuModelExecutor,
    mesh: &PolyMesh,
    operation: &Operation,
) -> (PolyMesh, OperationPlan) {
    let recipe = plan(mesh, operation).unwrap();
    let reference = evaluate_reference(&recipe).unwrap();
    let actual = executor
        .evaluate(ctx, &recipe)
        .unwrap()
        .finish(ctx)
        .unwrap();
    assert_eq!(actual.mesh(), &reference);
    assert!(actual.stats().constructed_vertices > 0);
    validate(&reference).unwrap();
    (reference, recipe)
}

fn incidence(mesh: &PolyMesh) -> BTreeMap<[VertexId; 2], usize> {
    let mut result = BTreeMap::new();
    for face in mesh.faces.values() {
        assert_eq!(face.vertices.len(), 4);
        for i in 0..4 {
            let mut edge = [face.vertices[i], face.vertices[(i + 1) % 4]];
            edge.sort();
            *result.entry(edge).or_default() += 1;
        }
    }
    result
}

fn exact_retained_faces(source: &PolyMesh, result: &PolyMesh, outside: &BTreeSet<FaceId>) {
    assert!(!outside.is_empty());
    for id in outside {
        let face = &source.faces[id];
        assert_eq!(result.faces.get(id), Some(face));
        for vertex in &face.vertices {
            assert_eq!(result.vertices.get(vertex), source.vertices.get(vertex));
        }
        assert_eq!(
            result.game_attributes.uv1.get(id),
            source.game_attributes.uv1.get(id)
        );
        assert_eq!(
            result.game_attributes.colors.get(id),
            source.game_attributes.colors.get(id)
        );
        for i in 0..face.vertices.len() {
            let mut pair = [
                face.vertices[i],
                face.vertices[(i + 1) % face.vertices.len()],
            ];
            pair.sort();
            let (edge_id, edge) = source
                .edges
                .iter()
                .find(|(_, e)| {
                    let mut vertices = e.vertices;
                    vertices.sort();
                    vertices == pair
                })
                .unwrap();
            assert_eq!(result.edges.get(edge_id), Some(edge));
        }
    }
}

fn star(mesh: &PolyMesh, degree: usize, depth: f64) -> Operation {
    let at = |x: f32, y: f32| {
        *mesh
            .vertices
            .iter()
            .find(|(_, p)| **p == [x, y, 0.])
            .unwrap()
            .0
    };
    let center = at(0., 0.);
    let arms = [at(-1., 0.), at(1., 0.), at(0., 1.), at(0., -1.)];
    let edges = arms[..degree]
        .iter()
        .map(|v| {
            *mesh
                .edges
                .iter()
                .find(|(_, e)| e.vertices.contains(&center) && e.vertices.contains(v))
                .unwrap()
                .0
        })
        .collect();
    let faces = mesh
        .faces
        .iter()
        .filter(|(_, f)| {
            f.vertices.iter().all(|v| {
                let p = mesh.vertices[v];
                p[0].abs() <= 2. && p[1].abs() <= 2.
            })
        })
        .map(|(id, _)| *id)
        .collect();
    Operation::QuadProfileGraph {
        faces,
        edges,
        params: mesh_model::quad_profile_graph::Params {
            width: 0.25,
            floor_width: 0.125,
            depth,
            support: vec![],
            max_displacement: 0.3,
        },
    }
}

fn projected_attributes(mesh: &PolyMesh) {
    for (id, face) in &mesh.faces {
        assert_eq!(face.material, 3);
        for (corner, v) in face.vertices.iter().enumerate() {
            let p = mesh.vertices[v];
            let uv = [p[0] / 8. + 0.5, p[1] / 8. + 0.5];
            let color = [0.2 + 0.025 * p[0], 0.4 + 0.025 * p[1], 0.6, 1.];
            for (k, expected) in uv.into_iter().enumerate() {
                assert!((face.corner_uvs[corner][k] - expected).abs() < 1e-6);
                assert!((mesh.game_attributes.uv1[id][corner][k] - expected * 0.5).abs() < 1e-6);
            }
            for (k, expected) in color.into_iter().enumerate() {
                assert!((mesh.game_attributes.colors[id][corner][k] - expected).abs() < 1e-6);
            }
        }
    }
}

fn profile_geometry(
    mesh: &PolyMesh,
    recipe: &OperationPlan,
    depth: f64,
    degree: usize,
    floor_width: f64,
) {
    let floor = &recipe.output_roles["floor"];
    assert!(!floor.is_empty());
    assert!(!recipe.output_roles["walls"].is_empty());
    assert!(!recipe.output_roles["shoulders"].is_empty());
    let mut floor_area = 0_f64;
    for id in floor {
        let face = &mesh.faces[id];
        let points: Vec<_> = face.vertices.iter().map(|v| mesh.vertices[v]).collect();
        assert!(points.iter().all(|p| (p[2] as f64 - depth).abs() < 1e-6));
        floor_area += (0..4)
            .map(|i| {
                points[i][0] as f64 * points[(i + 1) % 4][1] as f64
                    - points[i][1] as f64 * points[(i + 1) % 4][0] as f64
            })
            .sum::<f64>()
            .abs()
            / 2.;
    }
    let expected = degree as f64 * 2. * floor_width + 4. * floor_width * floor_width;
    assert!(
        (floor_area - expected).abs() < 1e-6,
        "floor area {floor_area} vs {expected}"
    );
    for id in &recipe.output_roles["shoulders"] {
        assert!(
            mesh.faces[id]
                .vertices
                .iter()
                .all(|v| mesh.vertices[v][2].abs() < 1e-6)
        );
    }
}

#[test]
fn actual_gpu_local_t_x_profiles_preserve_outside_attributes_and_shell() {
    let ctx = GpuContext::new().unwrap();
    eprintln!(
        "quad profile graph actual adapter: {:?}",
        ctx.adapter_info()
    );
    let executor = GpuModelExecutor::new(&ctx).unwrap();
    let mut source = grid();
    // A complete perimeter crease is a useful authored shell boundary. Partial
    // interior crease grids can fold downstream subdivision independently of
    // profile construction, so do not conflate that case with locality checks.
    let source_incidence = incidence(&source);
    for edge in source.edges.values_mut() {
        let mut pair = edge.vertices;
        pair.sort();
        if source_incidence[&pair] == 1 {
            edge.crease = 1.;
        }
    }
    for (degree, depth) in [(3, -0.25), (4, 0.25)] {
        let operation = star(&source, degree, depth);
        let outside: BTreeSet<_> = source
            .faces
            .iter()
            .filter(|(_, f)| f.vertices.iter().all(|v| source.vertices[v][0] <= -3.))
            .map(|(id, _)| *id)
            .collect();
        let (mesh, recipe) = execute(&ctx, &executor, &source, &operation);
        exact_retained_faces(&source, &mesh, &outside);
        projected_attributes(&mesh);
        profile_geometry(&mesh, &recipe, depth, degree, 0.125);
        assert!(!recipe.output_roles.is_empty());
        assert!(
            mesh.vertices
                .values()
                .any(|p| (p[2] as f64 - depth).abs() < 1e-6)
        );
        let uses = incidence(&mesh);
        assert!(uses.values().all(|&n| n == 1 || n == 2));
        assert_eq!(uses.values().filter(|&&n| n == 1).count(), 32);
        assert_eq!(
            mesh.vertices.len() as isize - mesh.edges.len() as isize + mesh.faces.len() as isize,
            1
        );
        let (shell, _) = execute(
            &ctx,
            &executor,
            &mesh,
            &Operation::QuadShell {
                faces: mesh.faces.keys().copied().collect(),
                params: quad_shell::QuadShellParams {
                    thickness: 0.03125,
                    placement: variable_shell::ShellPlacement::Inward,
                    weights: vec![],
                },
            },
        );
        assert!(incidence(&shell).values().all(|&n| n == 2));
        let (subdivision, _) = execute(
            &ctx,
            &executor,
            &shell,
            &Operation::Subdivide {
                faces: shell.faces.keys().copied().collect(),
            },
        );
        assert_eq!(subdivision.faces.len(), 4 * shell.faces.len());
        assert!(incidence(&subdivision).values().all(|&n| n == 2));
    }
}

#[test]
fn actual_gpu_true_120_degree_y_profile_has_shared_connected_junction() {
    let root3 = 3_f64.sqrt();
    let points = [
        [0., 0., 0.],
        [1., 0., 0.],
        [-0.5, root3 / 2., 0.],
        [-0.5, -root3 / 2., 0.],
        [0.5, root3 / 2., 0.],
        [-1., 0., 0.],
        [0.5, -root3 / 2., 0.],
    ];
    let mut text = String::new();
    for p in points {
        text.push_str(&format!("v {} {} {}\n", p[0], p[1], p[2]));
    }
    text.push_str("f 1 2 5 3\nf 1 3 6 4\nf 1 4 7 2\n");
    let coarse = obj::import_obj(&text, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh;
    let ctx = GpuContext::new().unwrap();
    eprintln!("quad profile Y actual adapter: {:?}", ctx.adapter_info());
    let executor = GpuModelExecutor::new(&ctx).unwrap();
    let (source, _) = execute(
        &ctx,
        &executor,
        &coarse,
        &Operation::SubdivideFaces {
            faces: coarse.faces.keys().copied().collect(),
            segments: 2,
        },
    );
    let center = *source
        .vertices
        .iter()
        .find(|(_, p)| **p == [0., 0., 0.])
        .unwrap()
        .0;
    let edges: Vec<_> = source
        .edges
        .iter()
        .filter(|(_, e)| e.vertices.contains(&center))
        .map(|(id, _)| *id)
        .collect();
    assert_eq!(edges.len(), 3);
    let rays: Vec<_> = edges
        .iter()
        .map(|id| {
            let v = source.edges[id]
                .vertices
                .into_iter()
                .find(|v| *v != center)
                .unwrap();
            source.vertices[&v]
        })
        .collect();
    for i in 0..3 {
        for j in i + 1..3 {
            let dot: f32 = (0..3).map(|k| rays[i][k] * rays[j][k]).sum();
            let lengths = (rays[i].iter().map(|x| x * x).sum::<f32>()
                * rays[j].iter().map(|x| x * x).sum::<f32>())
            .sqrt();
            assert!((dot / lengths + 0.5).abs() < 1e-6);
        }
    }
    let (mesh, recipe) = execute(
        &ctx,
        &executor,
        &source,
        &Operation::QuadProfileGraph {
            faces: source.faces.keys().copied().collect(),
            edges,
            params: mesh_model::quad_profile_graph::Params {
                width: 0.12,
                floor_width: 0.06,
                depth: -0.02,
                support: vec![],
                max_displacement: 0.05,
            },
        },
    );
    let uses = incidence(&mesh);
    assert!(uses.values().all(|&n| n == 1 || n == 2));
    assert_eq!(
        mesh.vertices.len() as isize - mesh.edges.len() as isize + mesh.faces.len() as isize,
        1
    );
    assert!(!recipe.output_roles.is_empty());
    assert!(mesh.vertices.values().any(|p| (p[2] + 0.02).abs() < 1e-6));
}

#[test]
fn actual_gpu_outer_mouth_support_stations_change_only_declared_boundary() {
    let source = grid();
    let at = |x: f32, y: f32| {
        *source
            .vertices
            .iter()
            .find(|(_, p)| **p == [x, y, 0.])
            .unwrap()
            .0
    };
    let center = at(3., 0.);
    let edges = [at(2., 0.), at(4., 0.), at(3., 1.)]
        .iter()
        .map(|v| {
            *source
                .edges
                .iter()
                .find(|(_, e)| e.vertices.contains(&center) && e.vertices.contains(v))
                .unwrap()
                .0
        })
        .collect();
    let faces = source
        .faces
        .iter()
        .filter(|(_, f)| {
            f.vertices.iter().all(|v| {
                let p = source.vertices[v];
                p[0] >= 1. && p[0] <= 4. && p[1].abs() <= 2.
            })
        })
        .map(|(id, _)| *id)
        .collect();
    let operation = Operation::QuadProfileGraph {
        faces,
        edges,
        params: mesh_model::quad_profile_graph::Params {
            width: 0.25,
            floor_width: 0.125,
            depth: -0.25,
            support: vec![0.25, 0.75],
            max_displacement: 0.5,
        },
    };
    let ctx = GpuContext::new().unwrap();
    eprintln!(
        "quad profile mouth actual adapter: {:?}",
        ctx.adapter_info()
    );
    let executor = GpuModelExecutor::new(&ctx).unwrap();
    let (mesh, recipe) = execute(&ctx, &executor, &source, &operation);
    projected_attributes(&mesh);
    assert!(!recipe.output_roles["mouths"].is_empty());
    assert!(!recipe.output_roles["caps"].is_empty());
    let uses = incidence(&mesh);
    assert!(uses.values().all(|&n| n == 1 || n == 2));
    assert_eq!(
        mesh.vertices.len() as isize - mesh.edges.len() as isize + mesh.faces.len() as isize,
        1
    );
    let boundary_vertices: BTreeSet<_> = uses
        .iter()
        .filter(|(_, n)| **n == 1)
        .flat_map(|(edge, _)| edge)
        .copied()
        .collect();
    assert!(
        boundary_vertices
            .iter()
            .any(|v| mesh.vertices[v][0] == 4. && mesh.vertices[v][2] == -0.25)
    );
    for edge in source.edges.values() {
        if edge.vertices.iter().all(|v| source.vertices[v][0] == 4.)
            && edge
                .vertices
                .iter()
                .all(|v| source.vertices[v][1].abs() <= 1.)
        {
            continue;
        }
        let mut pair = edge.vertices;
        pair.sort();
        if incidence(&source)[&pair] == 1 {
            for v in edge.vertices {
                assert_eq!(mesh.vertices.get(&v), source.vertices.get(&v));
            }
        }
    }
    for z in [-0.25, -0.1875, -0.0625, 0.] {
        assert!(
            boundary_vertices
                .iter()
                .any(|v| mesh.vertices[v][0] == 4. && mesh.vertices[v][2] == z)
        );
    }
}
