//! Actual-adapter construction for attached graph relief and its shell workflow.
use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
use mesh_model::quad_detail_graph::{Node, Params};
use mesh_model::*;
use std::collections::{BTreeMap, BTreeSet};

fn source() -> PolyMesh {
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
    for face in mesh.faces.values_mut() {
        face.material = 3;
        face.corner_uvs = face
            .vertices
            .iter()
            .map(|v| {
                let p = mesh.vertices[v];
                [p[0] / 8. + 0.5, p[1] / 8. + 0.5]
            })
            .collect();
    }
    mesh
}
fn graph(mesh: &PolyMesh) -> Operation {
    let at = |x: i32, y: i32| {
        *mesh
            .vertices
            .iter()
            .find(|(_, p)| **p == [x as f32, y as f32, 0.])
            .unwrap()
            .0
    };
    let mut pairs = BTreeSet::new();
    let mut arm = |from: [i32; 2], to: [i32; 2]| {
        let n = (to[0] - from[0]).abs() + (to[1] - from[1]).abs();
        let dx = (to[0] - from[0]).signum();
        let dy = (to[1] - from[1]).signum();
        for i in 0..n {
            let mut pair = [
                at(from[0] + i * dx, from[1] + i * dy),
                at(from[0] + (i + 1) * dx, from[1] + (i + 1) * dy),
            ];
            pair.sort();
            pairs.insert(pair);
        }
    };
    arm([-3, -3], [3, -3]);
    arm([3, -3], [3, 3]);
    arm([3, 3], [-3, 3]);
    arm([-3, 3], [-3, -3]);
    arm([0, -3], [0, 2]);
    arm([-2, 0], [2, 0]);
    let edges: Vec<_> = pairs
        .iter()
        .map(|pair| {
            *mesh
                .edges
                .iter()
                .find(|(_, e)| {
                    let mut p = e.vertices;
                    p.sort();
                    p == *pair
                })
                .unwrap()
                .0
        })
        .collect();
    let vertices: BTreeSet<_> = pairs.iter().flatten().copied().collect();
    let nodes: Vec<_> = vertices
        .iter()
        .map(|v| {
            let p = mesh.vertices[v];
            let depth = if p[0].abs() == 3. || p[1].abs() == 3. {
                0.2
            } else if p[0] == 0. && p[1] == -2. {
                0.1
            } else if p[0] == 0. && p[1] == -1. {
                -0.1
            } else {
                -0.2
            };
            Node {
                vertex: *v,
                depth,
                width: None,
            }
        })
        .collect();
    Operation::QuadDetailGraph {
        edges,
        params: Params {
            width: 0.6,
            nodes,
            subdivisions: 4,
            max_displacement: 0.3,
        },
    }
}
fn execute(
    ctx: &GpuContext,
    executor: &GpuModelExecutor,
    mesh: &PolyMesh,
    op: &Operation,
) -> (PolyMesh, OperationPlan) {
    let recipe = plan(mesh, op).unwrap();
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
            let mut e = [face.vertices[i], face.vertices[(i + 1) % 4]];
            e.sort();
            *result.entry(e).or_default() += 1;
        }
    }
    result
}
#[test]
fn actual_gpu_attached_t_x_graph_survives_quad_shell_and_subdivision() {
    let ctx = GpuContext::new().unwrap();
    eprintln!(
        "quad detail junctions actual adapter: {:?}",
        ctx.adapter_info()
    );
    let executor = GpuModelExecutor::new(&ctx).unwrap();
    let source = source();
    let (mesh, recipe) = execute(&ctx, &executor, &source, &graph(&source));
    assert_eq!(mesh.faces.len(), 1024);
    assert_eq!(mesh.vertices.len(), 1089);
    assert!(!recipe.output_roles["junctions"].is_empty());
    assert!(!recipe.output_roles["transitions"].is_empty());
    assert_eq!(recipe.vertex_roles["junctions"].len(), 2);
    let uses = incidence(&mesh);
    assert_eq!(uses.values().filter(|&&n| n == 1).count(), 128);
    assert!(uses.values().all(|&n| n == 1 || n == 2));
    assert_eq!(
        mesh.vertices.len() as isize - mesh.edges.len() as isize + mesh.faces.len() as isize,
        1
    );
    for e in uses.iter().filter(|(_, n)| **n == 1).map(|(e, _)| e) {
        assert!(e.iter().all(|v| mesh.vertices[v][2] == 0.));
    }
    assert!(mesh.vertices.values().any(|p| p[2] > 0.19));
    assert!(mesh.vertices.values().any(|p| p[2] < -0.19));
    for face in mesh.faces.values() {
        assert_eq!(face.material, 3);
        for (v, uv) in face.vertices.iter().zip(&face.corner_uvs) {
            let p = mesh.vertices[v];
            assert!((uv[0] - (p[0] / 8. + 0.5)).abs() < 1e-6);
            assert!((uv[1] - (p[1] / 8. + 0.5)).abs() < 1e-6);
        }
    }
    let shell_op = Operation::QuadShell {
        faces: mesh.faces.keys().copied().collect(),
        params: quad_shell::QuadShellParams {
            thickness: 0.125,
            placement: variable_shell::ShellPlacement::Inward,
            weights: vec![],
        },
    };
    let (shell, _) = execute(&ctx, &executor, &mesh, &shell_op);
    assert!(incidence(&shell).values().all(|&n| n == 2));
    assert_eq!(
        shell.vertices.len() as isize - shell.edges.len() as isize + shell.faces.len() as isize,
        2
    );
    let op = Operation::Subdivide {
        faces: shell.faces.keys().copied().collect(),
    };
    let (smooth, _) = execute(&ctx, &executor, &shell, &op);
    assert_eq!(smooth.faces.len(), 4 * shell.faces.len());
    assert!(incidence(&smooth).values().all(|&n| n == 2));
}

#[test]
fn actual_gpu_genuine_nonorthogonal_y_retains_shared_valence_three_node() {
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
    eprintln!("nonorthogonal Y actual adapter: {:?}", ctx.adapter_info());
    let executor = GpuModelExecutor::new(&ctx).unwrap();
    let op = Operation::SubdivideFaces {
        faces: coarse.faces.keys().copied().collect(),
        segments: 2,
    };
    let (source, _) = execute(&ctx, &executor, &coarse, &op);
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
        .map(|(e, _)| *e)
        .collect();
    assert_eq!(edges.len(), 3);
    let vertices: BTreeSet<_> = edges
        .iter()
        .flat_map(|e| source.edges[e].vertices)
        .collect();
    // The source rays meet at 120 degrees, rather than three orthogonal grid arms.
    let rays: Vec<_> = vertices
        .iter()
        .filter(|&&v| v != center)
        .map(|v| source.vertices[v])
        .collect();
    for i in 0..3 {
        for j in i + 1..3 {
            let dot: f32 = (0..3).map(|k| rays[i][k] * rays[j][k]).sum();
            let lengths = (rays[i].iter().map(|v| v * v).sum::<f32>()
                * rays[j].iter().map(|v| v * v).sum::<f32>())
            .sqrt();
            assert!((dot / lengths + 0.5).abs() < 1e-6);
        }
    }
    let nodes: Vec<_> = vertices
        .iter()
        .map(|v| Node {
            vertex: *v,
            depth: -0.02,
            width: None,
        })
        .collect();
    let op = Operation::QuadDetailGraph {
        edges,
        params: Params {
            width: 0.12,
            nodes,
            subdivisions: 4,
            max_displacement: 0.05,
        },
    };
    let (mesh, recipe) = execute(&ctx, &executor, &source, &op);
    assert_eq!(mesh.faces.len(), 192);
    assert_eq!(recipe.vertex_roles["junctions"], vec![center]);
    assert_eq!(
        mesh.edges
            .values()
            .filter(|e| e.vertices.contains(&center))
            .count(),
        3
    );
    assert!((mesh.vertices[&center][2] + 0.02).abs() < 1e-7);
}
