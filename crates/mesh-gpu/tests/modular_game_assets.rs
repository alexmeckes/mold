use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
use mesh_model::{
    game::{BoundarySelector, GameOperation, Surface},
    *,
};
use std::collections::BTreeSet;

fn compare(
    ctx: &GpuContext,
    gpu: &GpuModelExecutor,
    source: &PolyMesh,
    operation: Operation,
) -> PolyMesh {
    let p = plan(source, &operation).unwrap();
    let expected = evaluate_reference(&p).unwrap();
    let materialized = gpu.evaluate(ctx, &p).unwrap().finish(ctx).unwrap();
    let actual = materialized.mesh();
    validate(&expected).unwrap();
    validate(actual).unwrap();
    assert_eq!(actual.faces, expected.faces);
    assert_eq!(actual.edges, expected.edges);
    assert_eq!(actual.game_attributes, expected.game_attributes);
    assert_eq!(actual.next_id, expected.next_id);
    assert_eq!(
        actual.vertices.keys().collect::<Vec<_>>(),
        expected.vertices.keys().collect::<Vec<_>>()
    );
    for (id, position) in &actual.vertices {
        for (a, b) in position.iter().zip(expected.vertices[id]) {
            assert!(
                (a - b).abs() < 2e-6,
                "vertex {id:?}: {position:?} != {:?}",
                expected.vertices[id]
            );
        }
    }
    actual.clone()
}
fn create(
    ctx: &GpuContext,
    gpu: &GpuModelExecutor,
    m: &PolyMesh,
    surface: Surface,
    origin: [f32; 3],
) -> PolyMesh {
    compare(
        ctx,
        gpu,
        m,
        Operation::Game(GameOperation::Create {
            surface,
            origin,
            material: 3,
        }),
    )
}
fn remove_faces(m: &mut PolyMesh, ids: &BTreeSet<FaceId>) {
    m.faces.retain(|id, _| !ids.contains(id));
    let used = m
        .faces
        .values()
        .flat_map(|f| f.vertices.iter().copied())
        .collect::<BTreeSet<_>>();
    m.vertices.retain(|v, _| used.contains(v));
    let pairs = m
        .faces
        .values()
        .flat_map(|f| {
            f.boundary_corner_pairs()
                .unwrap()
                .into_iter()
                .map(|(a, b)| {
                    let mut edge = [f.vertices[a], f.vertices[b]];
                    edge.sort();
                    edge
                })
                .collect::<Vec<_>>()
        })
        .collect::<BTreeSet<_>>();
    m.edges.retain(|_, e| {
        let mut pair = e.vertices;
        pair.sort();
        pairs.contains(&pair)
    });
    validate(m).unwrap();
}
#[test]
fn gpu_quad_bridge_grid_fill_and_variable_bezier_match_reference() {
    let ctx = GpuContext::new().unwrap();
    let gpu = GpuModelExecutor::new(&ctx).unwrap();
    let cable = create(
        &ctx,
        &gpu,
        &PolyMesh::default(),
        Surface::BezierSweep {
            control_points: [[0., 0., 0.], [0., 0., 1.], [1., 0., 2.], [1., 1., 3.]],
            segments: 16,
            sides: 8,
            radius: [0.1, 0.18],
            width: [0.15, 0.12],
            roll: [0., 1.],
            up: [1., 0., 0.],
            capped: true,
        },
        [0.; 3],
    );
    assert_eq!(cable.faces.len(), 130);
    assert!(cable.faces.values().all(|f| f.material == 3));
    let mut bridge = create(
        &ctx,
        &gpu,
        &PolyMesh::default(),
        Surface::Disc {
            radius: 1.,
            segments: 8,
        },
        [0.; 3],
    );
    bridge = create(
        &ctx,
        &gpu,
        &bridge,
        Surface::Disc {
            radius: 1.,
            segments: 8,
        },
        [0., 0., 2.],
    );
    for f in bridge.faces.values_mut() {
        if f.vertices.iter().all(|v| bridge.vertices[v][2] > 1.) {
            f.vertices.reverse();
            f.corner_uvs.reverse();
        }
    }
    let bridged = compare(
        &ctx,
        &gpu,
        &bridge,
        Operation::Game(GameOperation::QuadBridge {
            first: BoundarySelector {
                near: [0.; 3],
                max_distance: 0.2,
            },
            second: BoundarySelector {
                near: [0., 0., 2.],
                max_distance: 0.2,
            },
            segments: 3,
            twist: 1,
            material: 7,
        }),
    );
    assert_eq!(bridged.faces.len(), bridge.faces.len() + 24);
    assert_eq!(
        bridged.faces.values().filter(|f| f.material == 7).count(),
        24
    );
    let mut grid = create(
        &ctx,
        &gpu,
        &PolyMesh::default(),
        Surface::SegmentedBox {
            size: [2.; 3],
            divisions: [2; 3],
        },
        [0.; 3],
    );
    let top = grid
        .faces
        .iter()
        .filter(|(_, f)| f.vertices.iter().all(|v| grid.vertices[v][2] > 0.9))
        .map(|(&id, _)| id)
        .collect();
    remove_faces(&mut grid, &top);
    let filled = compare(
        &ctx,
        &gpu,
        &grid,
        Operation::Game(GameOperation::GridFill {
            boundary: BoundarySelector {
                near: [0., 0., 1.],
                max_distance: 0.1,
            },
            columns: 2,
            rows: 2,
            material: 8,
        }),
    );
    assert_eq!(filled.faces.len(), grid.faces.len() + 4);
    assert_eq!(filled.faces.values().filter(|f| f.material == 8).count(), 4);
}
#[test]
fn gpu_attributed_extrusion_then_subdivision_preserves_distinct_corner_charts() {
    let ctx = GpuContext::new().unwrap();
    let gpu = GpuModelExecutor::new(&ctx).unwrap();
    let mut cube = compare(
        &ctx,
        &gpu,
        &PolyMesh::default(),
        Operation::Primitive(Primitive::Box { size: [2.; 3] }),
    );
    for (&id, f) in &mut cube.faces {
        f.material = id.0 as u32;
        cube.game_attributes.uv1.insert(
            id,
            (0..f.vertices.len())
                .map(|i| [i as f32 * 0.25, id.0 as f32])
                .collect(),
        );
        cube.game_attributes.colors.insert(
            id,
            (0..f.vertices.len())
                .map(|i| [i as f32 * 0.25, 0.2, 0.4, 1.])
                .collect(),
        );
    }
    for e in cube.edges.values_mut() {
        e.seam = true;
        e.crease = 1.;
    }
    let top = *cube
        .faces
        .iter()
        .find(|(_, f)| f.vertices.iter().all(|v| cube.vertices[v][2] > 0.9))
        .unwrap()
        .0;
    let extruded = compare(
        &ctx,
        &gpu,
        &cube,
        Operation::Extrude {
            faces: vec![top],
            offset: [0., 0., 0.5],
        },
    );
    assert_eq!(
        extruded.game_attributes.uv1[&top],
        cube.game_attributes.uv1[&top]
    );
    assert_eq!(extruded.game_attributes.colors.len(), extruded.faces.len());
    let subdivided = compare(
        &ctx,
        &gpu,
        &extruded,
        Operation::Subdivide {
            faces: extruded.faces.keys().copied().collect(),
        },
    );
    assert_eq!(subdivided.game_attributes.uv1.len(), subdivided.faces.len());
    assert_eq!(
        subdivided.game_attributes.colors.len(),
        subdivided.faces.len()
    );
    assert!(subdivided.edges.values().any(|e| e.seam));
    assert!(
        subdivided
            .game_attributes
            .uv1
            .values()
            .any(|uv| uv[0] != uv[2])
    );
}
