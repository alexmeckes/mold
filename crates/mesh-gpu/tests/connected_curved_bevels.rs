//! Actual GPU construction of the three connected curved-bevel primitives.
use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
use mesh_model::*;

fn grid(nx: usize, ny: usize, warped: bool) -> PolyMesh {
    let mut obj = String::new();
    for y in 0..=ny {
        for x in 0..=nx {
            obj.push_str(&format!("v {} {y} 0\n", x as f64 - nx as f64 / 2.));
        }
    }
    for y in 0..ny {
        for x in 0..nx {
            let a = y * (nx + 1) + x + 1;
            obj.push_str(&format!("f {a} {} {} {}\n", a + 1, a + nx + 2, a + nx + 1));
        }
    }
    let mut m = obj::import_obj(&obj, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh;
    for p in m.vertices.values_mut() {
        if warped {
            p[2] = -0.2 * p[0].abs() + 0.01 * p[1] * p[1];
        }
    }
    for (&id, f) in &mut m.faces {
        f.quad_diagonal = Some(QuadDiagonal::ZeroTwo);
        f.material = 3;
        f.shading = FaceShading::Smooth;
        m.game_attributes.uv1.insert(id, f.corner_uvs.clone());
        m.game_attributes
            .colors
            .insert(id, vec![[0.4, 0.5, 0.6, 1.]; 4]);
    }
    m
}
fn chain(m: &PolyMesh) -> Vec<EdgeId> {
    m.edges
        .iter()
        .filter_map(|(&id, e)| {
            e.vertices
                .iter()
                .all(|v| m.vertices[v][0] == 0.)
                .then_some(id)
        })
        .collect()
}
fn compare(
    ctx: &GpuContext,
    exec: &GpuModelExecutor,
    m: &PolyMesh,
    op: Operation,
) -> OperationPlan {
    let p = plan(m, &op).unwrap();
    let reference = evaluate_reference(&p).unwrap();
    let actual = exec.evaluate(ctx, &p).unwrap().finish(ctx).unwrap();
    assert!(actual.stats().constructed_vertices > 0);
    assert!(actual.stats().constructed_faces > 0);
    assert_eq!(actual.mesh(), &reference);
    validate(actual.mesh()).unwrap();
    for id in &p.output_roles["faces"] {
        assert!(reference.game_attributes.uv1.contains_key(id));
        assert!(reference.game_attributes.colors.contains_key(id));
    }
    p
}
#[test]
fn actual_gpu_station_cuts_connected_junctions_and_progressive_terminations() {
    let ctx = GpuContext::new().unwrap();
    let exec = GpuModelExecutor::new(&ctx).unwrap();
    let m = grid(4, 4, false);
    let p = compare(
        &ctx,
        &exec,
        &m,
        Operation::InsertQuadChainStations {
            edges: chain(&m),
            params: quad_chain_stations::Params {
                distances: vec![0.5, 1.5, 3.5],
            },
        },
    );
    assert_eq!(p.edge_roles["chain"].len(), 7);
    for (i, y) in [0.5, 1.5, 3.5].into_iter().enumerate() {
        assert_eq!(
            p.topology.vertices[&p.vertex_roles[&format!("station_{i}")][0]],
            [0., y, 0.]
        );
    }
    let m = grid(8, 8, true);
    let edges = m
        .edges
        .iter()
        .filter_map(|(&id, e)| {
            let [a, b] = e.vertices.map(|v| m.vertices[&v]);
            ((a[1] == 3. && b[1] == 3. && a[0] >= 0. && b[0] >= 0. && a[0] <= 3. && b[0] <= 3.)
                || (a[0] == 0.
                    && b[0] == 0.
                    && a[1] >= 3.
                    && b[1] >= 3.
                    && a[1] <= 6.
                    && b[1] <= 6.))
                .then_some(id)
        })
        .collect::<Vec<_>>();
    for junction in [
        quad_corner_bevel::Junction::Miter,
        quad_corner_bevel::Junction::Patch,
    ] {
        let p = compare(
            &ctx,
            &exec,
            &m,
            Operation::BevelQuadChainsConnected {
                edges: edges.clone(),
                params: connected_quad_bevel::Params {
                    width: 0.15,
                    profile: vec![[1., 0.], [0.25, 0.25], [0., 1.]],
                    junction,
                },
            },
        );
        assert!(!p.output_roles["arm_a"].is_empty());
        assert!(!p.output_roles["arm_b"].is_empty());
    }
    let m = grid(2, 8, true);
    let mut row = m
        .vertices
        .iter()
        .filter(|(_, p)| p[0] == 0.)
        .map(|(_, p)| *p)
        .collect::<Vec<_>>();
    row.sort_by(|a, b| a[1].total_cmp(&b[1]));
    let mut d = vec![0.];
    for pair in row.windows(2) {
        let length = (0..3)
            .map(|k| (f64::from(pair[1][k]) - f64::from(pair[0][k])).powi(2))
            .sum::<f64>()
            .sqrt();
        d.push(d.last().unwrap() + length);
    }
    let p = compare(
        &ctx,
        &exec,
        &m,
        Operation::BevelQuadChainTerminated {
            edges: chain(&m),
            params: terminated_quad_bevel::Params {
                width: 0.15,
                profile: vec![
                    [1., 0.],
                    [0.5625, 0.0625],
                    [0.25, 0.25],
                    [0.0625, 0.5625],
                    [0., 1.],
                ],
                start_length: d[3],
                end_length: d[8] - d[5],
                start_poles: vec![terminated_quad_bevel::Pole::Vertex {
                    vertex: *m
                        .vertices
                        .iter()
                        .find(|(_, point)| **point == row[2])
                        .unwrap()
                        .0,
                }],
                end_poles: vec![(d[8] - d[6]).into()],
            },
        },
    );
    assert!(p.topology.faces.values().all(|f| f.vertices.len() == 4));
    for (role, valence) in [("poles_five", 5), ("poles_three", 3)] {
        assert_eq!(p.vertex_roles[role].len(), 2);
        for v in &p.vertex_roles[role] {
            assert_eq!(
                p.topology
                    .edges
                    .values()
                    .filter(|e| e.vertices.contains(v))
                    .count(),
                valence
            );
        }
    }
}
