use std::collections::{BTreeMap, BTreeSet};

use mesh_model::{
    game::{GameOperation, Surface},
    *,
};

fn rounded(size: [f32; 3], radius: f32, segments: u32, origin: [f32; 3]) -> Operation {
    Operation::Game(GameOperation::Create {
        surface: Surface::RoundedBox {
            size,
            radius,
            segments,
        },
        origin,
        material: 7,
    })
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3).map(|k| a[k] * b[k]).sum()
}

fn check(size: [f32; 3], radius: f32, segments: u32, origin: [f32; 3]) -> PolyMesh {
    let p = plan(
        &PolyMesh::default(),
        &rounded(size, radius, segments, origin),
    )
    .unwrap();
    let m = evaluate_reference(&p).unwrap();
    validate(&m).unwrap();
    let all: BTreeSet<_> = m.faces.keys().copied().collect();
    assert_eq!(
        p.output_roles["faces"]
            .iter()
            .copied()
            .collect::<BTreeSet<_>>(),
        all
    );
    assert_eq!(p.output_roles["top"].len(), 1);
    assert_eq!(p.output_roles["bottom"].len(), 1);
    assert_eq!(p.output_roles["side_faces"].len(), 4);
    assert_eq!(p.output_roles["edge_bands"].len(), 12 * segments as usize);
    assert!(!p.output_roles["corner_patches"].is_empty());
    let mut classified = BTreeSet::new();
    for role in [
        "top",
        "bottom",
        "side_faces",
        "edge_bands",
        "corner_patches",
    ] {
        for &f in &p.output_roles[role] {
            assert!(classified.insert(f), "overlapping role {role}");
        }
    }
    assert_eq!(classified, all);

    let mut points = BTreeSet::new();
    for v in m.vertices.values() {
        assert!(
            points.insert(v.map(f32::to_bits)),
            "unwelded coincident vertices"
        );
        // Independent rounded-box equation: offset of its inner rectangular solid.
        let delta: [f64; 3] = std::array::from_fn(|k| {
            ((f64::from(v[k]) - f64::from(origin[k])).abs()
                - (f64::from(size[k]) * 0.5 - f64::from(radius)))
            .max(0.)
        });
        assert!((dot(delta, delta).sqrt() - f64::from(radius)).abs() < 2e-6);
    }
    for k in 0..3 {
        let min = m
            .vertices
            .values()
            .map(|v| v[k])
            .fold(f32::INFINITY, f32::min);
        let max = m
            .vertices
            .values()
            .map(|v| v[k])
            .fold(f32::NEG_INFINITY, f32::max);
        assert_eq!(min, origin[k] - size[k] * 0.5);
        assert_eq!(max, origin[k] + size[k] * 0.5);
    }
    let mut incidence: BTreeMap<[VertexId; 2], Vec<bool>> = BTreeMap::new();
    for f in m.faces.values() {
        assert_eq!(f.material, 7);
        let mut normal = [0.; 3];
        let mut center = [0.; 3];
        for i in 0..f.vertices.len() {
            let a = m.vertices[&f.vertices[i]].map(f64::from);
            let b = m.vertices[&f.vertices[(i + 1) % f.vertices.len()]].map(f64::from);
            for k in 0..3 {
                normal[k] += (a[(k + 1) % 3] - b[(k + 1) % 3]) * (a[(k + 2) % 3] + b[(k + 2) % 3]);
                center[k] += (a[k] - f64::from(origin[k])) / f.vertices.len() as f64;
            }
            let mut edge = [f.vertices[i], f.vertices[(i + 1) % f.vertices.len()]];
            let forward = edge[0] < edge[1];
            edge.sort();
            incidence.entry(edge).or_default().push(forward);
        }
        assert!(dot(normal, normal) > 1e-14, "degenerate face");
        assert!(dot(normal, center) > 0., "inward face");
    }
    assert!(
        incidence
            .values()
            .all(|uses| uses.len() == 2 && uses[0] != uses[1])
    );
    assert_eq!(
        m.vertices.len() as isize - incidence.len() as isize + m.faces.len() as isize,
        2
    );
    for role in ["top", "bottom", "side_faces"] {
        for id in &p.output_roles[role] {
            assert_eq!(m.faces[id].vertices.len(), 4);
        }
    }
    m
}

#[test]
fn rounded_box_has_metric_rounds_six_panels_and_closed_outward_topology() {
    for segments in [1, 2, 3, 5, 8, 16] {
        check([4., 3., 2.], 0.375, segments, [0.; 3]);
    }
}

#[test]
fn rounded_box_translation_material_and_different_dimensions() {
    let origin = [0.5, -0.25, 0.125];
    let a = check([3., 2., 5.], 0.25, 4, [0.; 3]);
    let b = check([3., 2., 5.], 0.25, 4, origin);
    assert_eq!(a.faces, b.faces);
    assert_eq!(a.edges, b.edges);
    for (id, p) in a.vertices {
        let q = b.vertices[&id];
        for k in 0..3 {
            assert!((q[k] - (p[k] + origin[k])).abs() < 1e-6);
        }
    }
}

#[test]
fn rounded_box_rejects_invalid_or_unrepresentable_controls() {
    let source = PolyMesh::default();
    for (size, radius, segments, origin) in [
        ([0., 2., 2.], 0.25, 3, [0.; 3]),
        ([-2., 2., 2.], 0.25, 3, [0.; 3]),
        ([f32::NAN, 2., 2.], 0.25, 3, [0.; 3]),
        ([f32::INFINITY, 2., 2.], 0.25, 3, [0.; 3]),
        ([2.; 3], 0., 3, [0.; 3]),
        ([2.; 3], -0.25, 3, [0.; 3]),
        ([2.; 3], 1., 3, [0.; 3]),
        ([2.; 3], 1.25, 3, [0.; 3]),
        ([2.; 3], f32::NAN, 3, [0.; 3]),
        ([2.; 3], f32::INFINITY, 3, [0.; 3]),
        ([2.; 3], 0.25, 0, [0.; 3]),
        ([2.; 3], 0.25, 17, [0.; 3]),
        ([2.; 3], 0.25, u32::MAX, [0.; 3]),
        ([2.; 3], 0.25, 3, [f32::NAN, 0., 0.]),
        ([2.; 3], 0.25, 3, [1e20, 0., 0.]),
    ] {
        assert!(
            plan(&source, &rounded(size, radius, segments, origin)).is_err(),
            "accepted {size:?}, radius {radius}, segments {segments}, origin {origin:?}"
        );
        assert_eq!(source, PolyMesh::default());
    }
}
