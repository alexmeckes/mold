//! Exact actual-GPU/reference comparison of all-quad routes; no fallback executor.
use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
use mesh_model::{
    controlled_quad_bevel::{Interpolation, StationAnchor, WidthControl, WidthStation},
    quad_bevel_route::{Ending, Params},
    terminated_quad_bevel::Pole,
    *,
};
use std::collections::{BTreeMap, BTreeSet};
fn grid(curved: bool) -> PolyMesh {
    let mut text = String::new();
    for y in -7..=7 {
        for x in -8..=8 {
            text.push_str(&format!(
                "v {x} {y} {}\n",
                if curved { -0.04 * f64::from(x * x) } else { 0. }
            ));
        }
    }
    for y in 0..14 {
        for x in 0..16 {
            let a = y * 17 + x + 1;
            text.push_str(&format!("f {} {} {} {}\n", a, a + 1, a + 18, a + 17));
        }
    }
    obj::import_obj(&text, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh
}
fn route(mesh: &PolyMesh, points: &[[i32; 2]], closed: bool) -> Vec<EdgeId> {
    let mut positions = vec![];
    for pair in points.windows(2) {
        let dx = (pair[1][0] - pair[0][0]).signum();
        let dy = (pair[1][1] - pair[0][1]).signum();
        let steps = (pair[1][0] - pair[0][0]).abs() + (pair[1][1] - pair[0][1]).abs();
        for i in 0..steps {
            positions.push([pair[0][0] + i * dx, pair[0][1] + i * dy]);
        }
    }
    positions.push(*points.last().unwrap());
    let ids = positions
        .iter()
        .map(|p| {
            *mesh
                .vertices
                .iter()
                .find(|(_, v)| v[0] == p[0] as f32 && v[1] == p[1] as f32)
                .unwrap()
                .0
        })
        .collect::<Vec<_>>();
    let mut result = ids
        .windows(2)
        .map(|p| {
            *mesh
                .edges
                .iter()
                .find(|(_, e)| e.vertices.contains(&p[0]) && e.vertices.contains(&p[1]))
                .unwrap()
                .0
        })
        .collect::<Vec<_>>();
    if closed && ids[0] != *ids.last().unwrap() {
        result.push(
            *mesh
                .edges
                .iter()
                .find(|(_, e)| {
                    e.vertices.contains(&ids[0]) && e.vertices.contains(ids.last().unwrap())
                })
                .unwrap()
                .0,
        );
    }
    result
}
fn params(closed: bool, s: usize) -> Params {
    Params {
        width: WidthControl::Constant { width: 0.25 },
        profile: (0..s)
            .map(|i| {
                let t = i as f64 / (s - 1) as f64;
                [(1. - t).powi(2), t * t]
            })
            .collect(),
        corner_support: vec![0.65],
        corner_bias: 0.,
        pole_offset: 0,
        start: if closed {
            None
        } else {
            Some(Ending {
                length: 3.,
                poles: if s == 3 { vec![] } else { vec![2.0.into()] },
            })
        },
        end: if closed {
            None
        } else {
            Some(Ending {
                length: 3.,
                poles: if s == 3 { vec![] } else { vec![2.0.into()] },
            })
        },
    }
}

fn fields(mesh: &mut PolyMesh) {
    for (&id, face) in &mut mesh.faces {
        face.material = 11;
        face.shading = FaceShading::Smooth;
        face.corner_uvs = face
            .vertices
            .iter()
            .map(|v| {
                let p = mesh.vertices[v];
                [0.1 * p[0] + 0.5, 0.1 * p[1] + 0.5]
            })
            .collect();
        mesh.game_attributes.uv1.insert(
            id,
            face.vertices
                .iter()
                .map(|v| {
                    let p = mesh.vertices[v];
                    [0.2 * p[0] + 0.7, 0.15 * p[1] + 0.4]
                })
                .collect(),
        );
        mesh.game_attributes.colors.insert(
            id,
            face.vertices
                .iter()
                .map(|v| color(mesh.vertices[v]))
                .collect(),
        );
    }
}
fn color(p: [f32; 3]) -> [f32; 4] {
    [
        0.5 + 0.02 * p[0],
        0.5 + 0.02 * p[1],
        0.3 + 0.01 * p[0] + 0.01 * p[1],
        1.,
    ]
}
fn compare(
    ctx: &GpuContext,
    exec: &GpuModelExecutor,
    source: &PolyMesh,
    edges: Vec<EdgeId>,
    controls: Params,
) -> (OperationPlan, PolyMesh) {
    let plan = plan(
        source,
        &Operation::BevelQuadRoute {
            edges,
            params: controls,
        },
    )
    .unwrap();
    let reference = evaluate_reference(&plan).unwrap();
    let actual = exec.evaluate(ctx, &plan).unwrap().finish(ctx).unwrap();
    assert!(actual.stats().constructed_vertices > 0);
    assert!(actual.stats().constructed_faces > 0);
    assert_eq!(actual.mesh(), &reference);
    validate(actual.mesh()).unwrap();
    for ids in plan.vertex_roles.values() {
        for id in ids {
            assert!(
                reference.vertices.contains_key(id),
                "retired vertex role {id:?}"
            );
        }
    }
    for ids in plan.edge_roles.values() {
        for id in ids {
            assert!(reference.edges.contains_key(id), "retired edge role {id:?}");
        }
    }
    for ids in plan.output_roles.values() {
        for id in ids {
            assert!(reference.faces.contains_key(id), "retired face role {id:?}");
        }
    }

    assert!(reference.faces.values().all(|f| f.vertices.len() == 4));
    for (&id, face) in &reference.faces {
        assert_eq!(face.material, 11);
        assert_eq!(face.shading, FaceShading::Smooth);
        assert_eq!(reference.game_attributes.uv1[&id].len(), 4);
        let colors = &reference.game_attributes.colors[&id];
        for (vertex, value) in face.vertices.iter().zip(colors) {
            let expected = color(reference.vertices[vertex]);
            for k in 0..4 {
                assert!(
                    (value[k] - expected[k]).abs() < 2e-6,
                    "affine color {id:?} {vertex:?}"
                );
            }
        }
        if let Some(old) = source.faces.get(&id) {
            assert_eq!(face, old);
            assert_eq!(
                reference.game_attributes.uv1[&id],
                source.game_attributes.uv1[&id]
            );
            assert_eq!(colors, &source.game_attributes.colors[&id]);
        }
    }
    for (&id, p) in &source.vertices {
        if let Some(q) = reference.vertices.get(&id) {
            assert_eq!(p, q);
        }
    }
    (plan, reference)
}
fn rail(plan: &OperationPlan, mesh: &PolyMesh, role: &str, closed: bool) {
    let edges = &plan.edge_roles[role];
    let mut degree = BTreeMap::new();
    let mut adjacency: BTreeMap<VertexId, Vec<VertexId>> = BTreeMap::new();
    for id in edges {
        let [a, b] = mesh.edges[id].vertices;
        *degree.entry(a).or_insert(0) += 1;
        *degree.entry(b).or_insert(0) += 1;
        adjacency.entry(a).or_default().push(b);
        adjacency.entry(b).or_default().push(a);
    }
    assert!(!degree.is_empty());
    assert!(degree.values().all(|d| *d == 2 || (!closed && *d == 1)));
    let ends = degree
        .iter()
        .filter_map(|(v, d)| (*d == 1).then_some(*v))
        .collect::<BTreeSet<_>>();
    if closed {
        assert!(ends.is_empty());
    } else {
        assert_eq!(
            ends,
            BTreeSet::from([plan.vertex_roles["start"][0], plan.vertex_roles["end"][0]])
        );
    }
    let mut seen = BTreeSet::new();
    let mut pending = vec![*degree.keys().next().unwrap()];
    while let Some(v) = pending.pop() {
        if seen.insert(v) {
            pending.extend(&adjacency[&v]);
        }
    }
    assert_eq!(seen.len(), degree.len());
}
#[test]
fn actual_gpu_quad_routes_preserve_affine_fields_and_closed_rails() {
    let ctx = GpuContext::new().unwrap();
    eprintln!("quad routes actual adapter: {:?}", ctx.adapter_info());
    let exec = GpuModelExecutor::new(&ctx).unwrap();
    let mut source = grid(false);
    fields(&mut source);
    let edges = route(
        &source,
        &[[-4, -3], [4, -3], [4, 3], [-4, 3], [-4, -3]],
        true,
    );
    let mut parity_topologies = vec![];
    for (support, bias, offset) in [
        (vec![], 0., 0),
        (vec![], 0., 1),
        (vec![0.25, 0.75], 0.25, 1),
    ] {
        let mut controls = params(true, 5);
        controls.corner_support = support;
        controls.corner_bias = bias;
        controls.pole_offset = offset;
        let (p, m) = compare(&ctx, &exec, &source, edges.clone(), controls);
        assert_eq!(p.vertex_roles["corner_centers"].len(), 4);
        assert!(p.vertex_roles["poles_five"].is_empty());
        assert!(p.output_roles["tips"].is_empty());
        rail(&p, &m, "rail_left", true);
        rail(&p, &m, "rail_right", true);
        if p.vertex_roles["corner_support"].is_empty() {
            let mut topology = p.output_roles["junction"]
                .iter()
                .map(|id| {
                    let mut positions = m.faces[id]
                        .vertices
                        .iter()
                        .map(|v| m.vertices[v].map(f32::to_bits))
                        .collect::<Vec<_>>();
                    positions.sort();
                    positions
                })
                .collect::<Vec<_>>();
            topology.sort();
            parity_topologies.push(topology);
        }
    }
    assert_eq!(parity_topologies.len(), 2);
    assert_ne!(
        parity_topologies[0], parity_topologies[1],
        "pole parity must alter actual corner cells"
    );
}
#[test]
fn actual_gpu_turning_route_semantic_widths_endings_and_complete_rails() {
    let ctx = GpuContext::new().unwrap();
    eprintln!("quad routes actual adapter: {:?}", ctx.adapter_info());
    let exec = GpuModelExecutor::new(&ctx).unwrap();
    let mut source = grid(false);
    fields(&mut source);
    let at = |x: f32, y: f32| {
        *source
            .vertices
            .iter()
            .find(|(_, p)| p[0] == x && p[1] == y)
            .unwrap()
            .0
    };
    let edges = route(&source, &[[-5, 0], [0, 0], [0, 5]], false);
    let mut controls = params(false, 5);
    // Deterministic traversal begins at (-5,0), the smaller source vertex ID.
    controls.start.as_mut().unwrap().poles = vec![Pole::Vertex {
        vertex: at(-3., 0.),
    }];
    controls.end.as_mut().unwrap().poles = vec![Pole::Vertex { vertex: at(0., 3.) }];
    controls.width = WidthControl::Stations {
        stations: vec![
            WidthStation {
                anchor: StationAnchor::Vertex {
                    vertex: at(-5., 0.),
                },
                width: 0.125,
            },
            WidthStation {
                anchor: StationAnchor::Vertex { vertex: at(0., 0.) },
                width: 0.25,
            },
            WidthStation {
                anchor: StationAnchor::Vertex { vertex: at(0., 5.) },
                width: 0.375,
            },
        ],
        interpolation: Interpolation::SmoothStep,
    };
    controls.corner_support = vec![0.25, 0.75];
    controls.corner_bias = -0.25;
    controls.pole_offset = 1;
    let (p, m) = compare(&ctx, &exec, &source, edges, controls);
    assert!(!p.vertex_roles["width_stations"].is_empty());
    for (role, valence) in [("poles_five", 5), ("poles_three", 3)] {
        assert_eq!(p.vertex_roles[role].len(), 2);
        for v in &p.vertex_roles[role] {
            assert_eq!(
                m.edges.values().filter(|e| e.vertices.contains(v)).count(),
                valence
            );
        }
    }
    rail(&p, &m, "rail_left", false);
    rail(&p, &m, "rail_right", false);
}
