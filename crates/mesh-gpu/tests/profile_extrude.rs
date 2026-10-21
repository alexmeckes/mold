//! Real GPU construction of a plate with a persistent through-hole.
use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
use mesh_model::*;
use std::collections::{BTreeMap, BTreeSet};

fn profile() -> PolyMesh {
    let mut m = PolyMesh::default();
    // Outer CCW, hole CW as viewed from the positive normal.
    for (k, p) in [
        [-2., -2., 0.],
        [2., -2., 0.],
        [2., 2., 0.],
        [-2., 2., 0.],
        [-1., -1., 0.],
        [-1., 1., 0.],
        [1., 1., 0.],
        [1., -1., 0.],
    ]
    .into_iter()
    .enumerate()
    {
        m.vertices.insert(VertexId(k as u64 + 1), p);
    }
    m.faces.insert(
        FaceId(9),
        PolyFace {
            quad_diagonal: None,
            shading: Default::default(),
            vertices: (1..=8).map(VertexId).collect(),
            corner_uvs: (0..8).map(|k| [k as f32 * 0.125, 0.25]).collect(),
            material: 7,
            hole_starts: vec![4],
            hole_names: vec!["bore".into()],
        },
    );
    let mut id = 10;
    for ring in [[1, 2, 3, 4], [5, 6, 7, 8]] {
        for k in 0..4 {
            let mut vertices = [VertexId(ring[k]), VertexId(ring[(k + 1) % 4])];
            vertices.sort();
            m.edges.insert(
                EdgeId(id),
                PolyEdge {
                    vertices,
                    seam: true,
                    crease: 0.5,
                },
            );
            id += 1;
        }
    }
    m.next_id = id;
    validate(&m).unwrap();
    m
}
#[test]
fn gpu_closed_profile_has_analytic_volume_genus_and_open_bore() {
    let ctx = GpuContext::new().unwrap();
    let gpu = GpuModelExecutor::new(&ctx).unwrap();
    let source = profile();
    let p = plan(
        &source,
        &Operation::ExtrudeProfile {
            face: FaceId(9),
            height: 0.5,
        },
    )
    .unwrap();
    let expected = evaluate_reference(&p).unwrap();
    let snapshot = gpu.evaluate(&ctx, &p).unwrap().finish(&ctx).unwrap();
    let actual = snapshot.mesh().clone();
    assert_eq!(actual, expected);
    assert_eq!(source, profile());
    assert_eq!(p.output_roles["outer_walls"].len(), 4);
    assert_eq!(p.output_roles["hole_walls.bore"].len(), 4);
    for role in ["top", "bottom"] {
        let f = &actual.faces[&p.output_roles[role][0]];
        assert_eq!(f.hole_starts, [4]);
        assert_eq!(f.hole_names, ["bore"]);
    }
    let t = triangulate(&actual).unwrap();
    let mut volume = 0f64;
    let mut edges = BTreeSet::new();
    for f in &t.mesh.triangles {
        let v = f.map(|i| t.mesh.positions[i as usize].map(f64::from));
        let cross = [
            v[1][1] * v[2][2] - v[1][2] * v[2][1],
            v[1][2] * v[2][0] - v[1][0] * v[2][2],
            v[1][0] * v[2][1] - v[1][1] * v[2][0],
        ];
        volume += (v[0][0] * cross[0] + v[0][1] * cross[1] + v[0][2] * cross[2]) / 6.;
        for k in 0..3 {
            let mut e = [f[k], f[(k + 1) % 3]];
            e.sort();
            edges.insert(e);
        }
    }
    assert!((volume - 6.).abs() < 1e-10, "volume={volume}");
    assert_eq!(
        t.mesh.positions.len() as isize - edges.len() as isize + t.mesh.triangles.len() as isize,
        0,
        "closed genus one"
    );
    let index = spatial::SpatialIndex::new(&actual).unwrap();
    assert!(
        index
            .ray_cast([0., 0., 2.], [0., 0., -1.])
            .unwrap()
            .is_none()
    );
    let hit = index
        .ray_cast([1.5, 0., 2.], [0., 0., -1.])
        .unwrap()
        .unwrap();
    assert!((hit.point[2] - 0.5).abs() < 1e-12);
    for height in [0., -1., f32::NAN, f32::INFINITY] {
        assert!(
            plan(
                &source,
                &Operation::ExtrudeProfile {
                    face: FaceId(9),
                    height
                }
            )
            .is_err()
        );
    }
    // GPU output retains all wall and cap material/UV data, not just positions.
    assert!(actual.faces.values().all(|f| f.material == 7));
    let mut incidence = BTreeMap::new();
    for f in actual.faces.values() {
        for r in f.ring_ranges().unwrap() {
            for k in r.clone() {
                let j = if k + 1 == r.end { r.start } else { k + 1 };
                let mut e = [f.vertices[k], f.vertices[j]];
                e.sort();
                *incidence.entry(e).or_insert(0) += 1;
            }
        }
    }
    assert!(incidence.values().all(|&n| n == 2));
    let moved = plan(
        &actual,
        &Operation::Transform {
            vertices: actual.vertices.keys().copied().collect(),
            matrix: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
            offset: [0., 0., 1.],
        },
    )
    .unwrap();
    let chained = gpu
        .evaluate_from_snapshot(&ctx, &snapshot, &moved)
        .unwrap()
        .finish(&ctx)
        .unwrap();
    assert_eq!(chained.mesh(), &evaluate_reference(&moved).unwrap());
    let mut forged = moved.clone();
    forged.source.faces.get_mut(&FaceId(9)).unwrap().hole_names[0] = "different".into();
    assert!(
        gpu.evaluate_from_snapshot(&ctx, &snapshot, &forged)
            .is_err()
    );
}

#[test]
fn gpu_profile_flattened_corner_count_can_exceed_one_loop_budget() {
    let mut m = PolyMesh::default();
    let mut vertices = vec![];
    let mut uvs = vec![];
    let mut next = 1;
    let mut pairs = vec![];
    for (count, radius, sign) in [(40, 3f32, 1f32), (32, 1f32, -1f32)] {
        let start = vertices.len();
        for k in 0..count {
            let theta = sign * k as f32 * std::f32::consts::TAU / count as f32;
            let id = VertexId(next);
            next += 1;
            m.vertices
                .insert(id, [radius * theta.cos(), radius * theta.sin(), 0.]);
            vertices.push(id);
            uvs.push([k as f32 / count as f32, radius]);
        }
        for k in start..vertices.len() {
            let j = if k + 1 == vertices.len() {
                start
            } else {
                k + 1
            };
            pairs.push([vertices[k], vertices[j]]);
        }
    }
    let face = FaceId(next);
    next += 1;
    m.faces.insert(
        face,
        PolyFace {
            quad_diagonal: None,
            shading: Default::default(),
            vertices,
            corner_uvs: uvs,
            material: 2,
            hole_starts: vec![40],
            hole_names: vec!["round".into()],
        },
    );
    for mut vertices in pairs {
        vertices.sort();
        m.edges.insert(
            EdgeId(next),
            PolyEdge {
                vertices,
                seam: false,
                crease: 0.,
            },
        );
        next += 1;
    }
    m.next_id = next;
    validate(&m).unwrap();
    let plan = plan(&m, &Operation::ExtrudeProfile { face, height: 0.25 }).unwrap();
    let ctx = GpuContext::new().unwrap();
    let gpu = GpuModelExecutor::new(&ctx).unwrap();
    let actual = gpu.execute(&ctx, &plan).unwrap();
    assert_eq!(actual, evaluate_reference(&plan).unwrap());
    assert_eq!(
        actual.faces[&plan.output_roles["top"][0]].vertices.len(),
        72
    );
    assert_eq!(plan.output_roles["hole_walls.round"].len(), 32);
}
