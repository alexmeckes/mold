use mesh_model::*;
use std::collections::BTreeSet;

fn import(text: &str) -> PolyMesh {
    obj::import_obj(text, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh
}
fn vertex(mesh: &PolyMesh, point: [f32; 3]) -> VertexId {
    *mesh.vertices.iter().find(|(_, p)| **p == point).unwrap().0
}
fn ring(mesh: &PolyMesh, z: f32) -> Vec<EdgeId> {
    mesh.edges
        .iter()
        .filter_map(|(&id, edge)| {
            edge.vertices
                .iter()
                .all(|v| mesh.vertices[v][2] == z)
                .then_some(id)
        })
        .collect()
}
fn tube(split: bool) -> PolyMesh {
    let points: &[[f32; 2]] = if split {
        &[
            [-1., -1.],
            [0., -1.],
            [1., -1.],
            [1., 0.],
            [1., 1.],
            [0., 1.],
            [-1., 1.],
            [-1., 0.],
        ]
    } else {
        &[[-1., -1.], [1., -1.], [1., 1.], [-1., 1.]]
    };
    let mut text = String::new();
    for z in [0, 1] {
        for [x, y] in points {
            text.push_str(&format!("v {x} {y} {z}\n"));
        }
    }
    let n = points.len();
    for i in 0..n {
        text.push_str(&format!(
            "f {} {} {} {}\n",
            i + 1,
            (i + 1) % n + 1,
            (i + 1) % n + n + 1,
            i + n + 1
        ));
    }
    import(&text)
}
fn pins(mesh: &PolyMesh, z: f32) -> Vec<VertexId> {
    [[-1., -1., z], [1., -1., z], [1., 1., z], [-1., 1., z]]
        .map(|p| vertex(mesh, p))
        .to_vec()
}
fn resample(mesh: &PolyMesh, count: u32) -> Operation {
    let pins = pins(mesh, 1.);
    Operation::ResampleBoundary {
        edges: ring(mesh, 1.),
        seed: pins[0],
        pins,
        count,
    }
}
fn attributed(mesh: &mut PolyMesh) {
    for (&id, f) in &mut mesh.faces {
        f.material = 7;
        f.shading = FaceShading::Smooth;
        mesh.game_attributes.uv1.insert(id, f.corner_uvs.clone());
        mesh.game_attributes.colors.insert(
            id,
            f.vertices
                .iter()
                .map(|v| {
                    let p = mesh.vertices[v];
                    [(p[0] + 1.) / 2., (p[1] + 1.) / 2., p[2] / 4., 1.]
                })
                .collect(),
        );
    }
    for edge in mesh.edges.values_mut() {
        edge.seam = true;
        edge.crease = 0.375;
    }
}
fn edge_incidence(mesh: &PolyMesh, edge: &PolyEdge) -> usize {
    mesh.faces
        .values()
        .filter(|f| {
            f.boundary_corner_pairs().unwrap().iter().any(|&(i, j)| {
                let mut p = [f.vertices[i], f.vertices[j]];
                p.sort();
                p == edge.vertices
            })
        })
        .count()
}
fn triangle_normal(a: [f32; 3], b: [f32; 3], c: [f32; 3]) -> [f64; 3] {
    let u = std::array::from_fn::<_, 3, _>(|k| f64::from(b[k]) - f64::from(a[k]));
    let v = std::array::from_fn::<_, 3, _>(|k| f64::from(c[k]) - f64::from(a[k]));
    [
        u[1] * v[2] - u[2] * v[1],
        u[2] * v[0] - u[0] * v[2],
        u[0] * v[1] - u[1] * v[0],
    ]
}
#[test]
fn collar_increases_and_decreases_real_boundary_count_preserving_pins_and_attachment() {
    for (split, count) in [(false, 8), (true, 4)] {
        let mut mesh = tube(split);
        attributed(&mut mesh);
        let before = mesh.clone();
        let plan = plan(&mesh, &resample(&mesh, count)).unwrap();
        let out = evaluate_reference(&plan).unwrap();
        assert_eq!(mesh, before);
        assert_eq!(ring(&out, 1.).len(), count as usize);
        assert_eq!(ring(&out, 0.).len(), if split { 8 } else { 4 });
        assert_eq!(out.faces.len(), count as usize + if split { 8 } else { 4 });
        assert_eq!(
            out.vertices.len(),
            count as usize + if split { 8 } else { 4 }
        );
        assert_eq!(
            plan.vertex_roles["pins"]
                .iter()
                .copied()
                .collect::<BTreeSet<_>>(),
            pins(&mesh, 1.).into_iter().collect()
        );
        for v in &plan.vertex_roles["pins"] {
            assert_eq!(out.vertices[v], mesh.vertices[v]);
        }
        assert!(mesh.faces.keys().all(|id| !out.faces.contains_key(id)));
        assert!(
            out.faces.values().all(|f| f.vertices.len() == 3
                && f.material == 7
                && f.shading == FaceShading::Smooth)
        );
        for (&id, f) in &out.faces {
            assert_eq!(out.game_attributes.uv1[&id], f.corner_uvs);
            let p = f
                .vertices
                .iter()
                .map(|v| out.vertices[v])
                .collect::<Vec<_>>();
            let n = triangle_normal(p[0], p[1], p[2]);
            let cx = p.iter().map(|p| f64::from(p[0])).sum::<f64>() / 3.;
            let cy = p.iter().map(|p| f64::from(p[1])).sum::<f64>() / 3.;
            assert!(n[0] * cx + n[1] * cy > 0.);
            for (i, v) in f.vertices.iter().enumerate() {
                let p = out.vertices[v];
                assert_eq!(
                    out.game_attributes.colors[&id][i],
                    [(p[0] + 1.) / 2., (p[1] + 1.) / 2., p[2] / 4., 1.]
                );
            }
            assert!(!plan.provenance[&id].is_empty());
        }
        assert!(out.edges.values().all(|e| {
            let n = edge_incidence(&out, e);
            n == 1 || n == 2
        }));
        assert!(plan.edge_roles["loop"].iter().all(|id| {
            let e = &out.edges[id];
            e.seam && e.crease == 0.375
        }));
        if count == 4 {
            assert_eq!(
                out.vertices.keys().copied().collect::<BTreeSet<_>>(),
                mesh.vertices
                    .iter()
                    .filter_map(
                        |(&v, p)| (p[2] == 0. || p[0].abs() == 1. && p[1].abs() == 1.).then_some(v)
                    )
                    .collect()
            );
        }
    }
}

#[test]
fn planar_face_resamples_fields_and_retains_face_identity_and_area() {
    let mut mesh = import("v -1 -1 0\nv 1 -1 0\nv 1 1 0\nv -1 1 0\nf 1 2 3 4\n");
    attributed(&mut mesh);
    let pins = mesh.faces.values().next().unwrap().vertices.clone();
    let op = Operation::ResampleBoundary {
        edges: ring(&mesh, 0.),
        seed: pins[0],
        pins: pins.clone(),
        count: 8,
    };
    let p = plan(&mesh, &op).unwrap();
    let out = evaluate_reference(&p).unwrap();
    let id = *mesh.faces.keys().next().unwrap();
    assert_eq!(p.output_roles["faces"], vec![id]);
    assert_eq!(out.faces[&id].vertices.len(), 8);
    let f = &out.faces[&id];
    let area = f
        .vertices
        .iter()
        .zip(f.vertices.iter().cycle().skip(1))
        .map(|(a, b)| {
            let a = out.vertices[a];
            let b = out.vertices[b];
            f64::from(a[0]) * f64::from(b[1]) - f64::from(a[1]) * f64::from(b[0])
        })
        .sum::<f64>()
        / 2.;
    assert_eq!(area, 4.);
    for (i, v) in f.vertices.iter().enumerate() {
        let p = out.vertices[v];
        assert_eq!(
            out.game_attributes.colors[&id][i],
            [(p[0] + 1.) / 2., (p[1] + 1.) / 2., 0., 1.]
        );
    }
    let again = Operation::ResampleBoundary {
        edges: ring(&out, 0.),
        seed: pins[0],
        pins,
        count: 4,
    };
    let reduced = evaluate_reference(&plan(&out, &again).unwrap()).unwrap();
    assert_eq!(reduced.vertices, mesh.vertices);
    assert_eq!(reduced.faces, mesh.faces);
    assert_eq!(reduced.game_attributes, mesh.game_attributes);
}

fn bridge_source() -> PolyMesh {
    import(
        "v -1 -1 0\nv 1 -1 0\nv 1 1 0\nv -1 1 0\nv -1 -1 4\nv 1 -1 4\nv 1 1 4\nv -1 1 4\nf 4 3 2 1\nf 5 6 7 8\n",
    )
}
fn bridge(mesh: &PolyMesh) -> Operation {
    Operation::CurvedBridge {
        first: ring(mesh, 0.),
        second: ring(mesh, 4.),
        first_anchor: [-1., -1., 0.],
        second_anchor: [-1., -1., 4.],
        anchor_tolerance: 0.01,
        controls: [[0.5, 0., 1.], [0.5, 0., 3.]],
        segments: 4,
        bulge_scale: 1.,
        twist_radians: 0.,
    }
}
#[test]
fn cubic_bridge_has_analytic_curvature_closed_attachment_volume_and_attributes() {
    let mut mesh = bridge_source();
    attributed(&mut mesh);
    let before = mesh.clone();
    let p = plan(&mesh, &bridge(&mesh)).unwrap();
    let out = evaluate_reference(&p).unwrap();
    assert_eq!(mesh, before);
    assert_eq!(p.output_roles["bridge"].len(), 16);
    assert_eq!(out.faces.len(), 18);
    assert_eq!(out.vertices.len(), 20);
    for (&v, &point) in &mesh.vertices {
        assert_eq!(out.vertices[&v], point);
    }
    let ring = &p.vertex_roles["ring_2"];
    for v in ring {
        let q = out.vertices[v];
        assert_eq!(q[2], 2.);
        assert!((q[0] - 0.375).abs() == 1.);
        assert_eq!(q[1].abs(), 1.);
    }
    assert!(out.edges.values().all(|e| edge_incidence(&out, e) == 2));
    let mut volume = 0.;
    let mut area = 0.;
    for (&id, f) in &out.faces {
        if !mesh.faces.contains_key(&id) {
            assert!(f.quad_diagonal.is_some());
            assert_eq!(f.material, 7);
            assert_eq!(f.shading, FaceShading::Smooth);
            assert_eq!(out.game_attributes.uv1[&id], f.corner_uvs);
            assert_eq!(p.provenance[&id].len(), 2);
        }
        for ts in [[0, 1, 2], [0, 2, 3]] {
            let [a, b, c] = ts.map(|i| out.vertices[&f.vertices[i]]);
            let n = triangle_normal(a, b, c);
            area += (n.iter().map(|v| v * v).sum::<f64>()).sqrt() / 2.;
            volume +=
                (f64::from(a[0]) * n[0] + f64::from(a[1]) * n[1] + f64::from(a[2]) * n[2]) / 6.;
        }
    }
    assert!((volume - 16.).abs() < 1e-10);
    assert!(area > 40.);
    for &id in &p.output_roles["bridge"] {
        let f = &out.faces[&id];
        for (i, v) in f.vertices.iter().enumerate() {
            let color = out.game_attributes.colors[&id][i];
            assert!((color[2] - out.vertices[v][2] / 4.).abs() < 0.04);
            assert_eq!(color[3], 1.);
        }
    }
    let mut reversed = bridge(&mesh);
    if let Operation::CurvedBridge { first, second, .. } = &mut reversed {
        first.reverse();
        second.reverse();
    }
    assert_eq!(
        out,
        evaluate_reference(&plan(&mesh, &reversed).unwrap()).unwrap()
    );
}

#[test]
fn bridge_scale_and_twist_sample_prescribed_midpoint_profile() {
    let mesh = bridge_source();
    let mut op = bridge(&mesh);
    if let Operation::CurvedBridge {
        bulge_scale,
        twist_radians,
        ..
    } = &mut op
    {
        *bulge_scale = 1.25;
        *twist_radians = 0.15;
    }
    let p = plan(&mesh, &op).unwrap();
    let out = evaluate_reference(&p).unwrap();
    let root = &p.vertex_roles["first"];
    for (i, v) in p.vertex_roles["ring_2"].iter().enumerate() {
        let q = out.vertices[v];
        let a = mesh.vertices[&root[i]];
        let (s, c) = 0.15f64.sin_cos();
        let expected = [
            0.375 + 1.25 * (f64::from(a[0]) * c - f64::from(a[1]) * s),
            1.25 * (f64::from(a[0]) * s + f64::from(a[1]) * c),
            2.,
        ];
        for k in 0..3 {
            assert!((f64::from(q[k]) - expected[k]).abs() < 2e-7);
        }
    }
}

#[test]
fn invalid_topology_anchor_fields_and_precision_reject_without_mutating_source() {
    let mesh = bridge_source();
    let before = mesh.clone();
    let mut op = bridge(&mesh);
    if let Operation::CurvedBridge { first_anchor, .. } = &mut op {
        *first_anchor = [0., 0., 0.];
    }
    assert!(plan(&mesh, &op).is_err());
    assert_eq!(mesh, before);
    let mut op = bridge(&mesh);
    if let Operation::CurvedBridge { controls, .. } = &mut op {
        *controls = [[1e20, 0., 1.], [-1e20, 0., 3.]];
    }
    assert!(plan(&mesh, &op).is_err());
    assert_eq!(mesh, before);
    let mut mismatch = mesh.clone();
    let id = *mismatch.faces.keys().next().unwrap();
    mismatch
        .game_attributes
        .uv1
        .insert(id, mismatch.faces[&id].corner_uvs.clone());
    assert!(plan(&mismatch, &bridge(&mismatch)).is_err());
    let tube = tube(false);
    let before = tube.clone();
    let mut op = resample(&tube, 8);
    if let Operation::ResampleBoundary { edges, .. } = &mut op {
        edges.pop();
    }
    assert!(plan(&tube, &op).is_err());
    assert_eq!(tube, before);
    let mut huge = tube.clone();
    let op = resample(&huge, 64);
    for p in huge.vertices.values_mut() {
        for x in p {
            *x *= 2f32.powi(30);
        }
    }
    // A large exactly representable binary rescale stays dimension-relative.
    let large = plan(&huge, &op);
    assert!(large.is_ok(), "{:?}", large.as_ref().err());
    let mut translated = tube.clone();
    let op = resample(&translated, 64);
    for p in translated.vertices.values_mut() {
        p[0] += 1e7;
    }
    assert!(plan(&translated, &op).is_err());
    let mut over = mesh.clone();
    for i in 0..16385 {
        over.vertices
            .insert(VertexId(100000 + i), [f32::NAN, 0., 0.]);
    }
    let error = plan(&over, &bridge(&mesh)).unwrap_err().to_string();
    assert!(error.contains("source") || error.contains("budget"));
}

#[test]
fn final_bridge_feature_audit_rejects_nearly_cancelling_corresponding_profiles() {
    let angle = std::f64::consts::PI - 0.0001;
    let (s, c) = angle.sin_cos();
    let points = [[-1., -1.], [1., -1.], [1., 1.], [-1., 1.]];
    let mut text = String::new();
    for [x, y] in points {
        text.push_str(&format!("v {} {} 0\n", 1. + x, y));
    }
    let mut second_anchor = [0.; 3];
    for (i, [x, y]) in points.into_iter().enumerate() {
        let p = [(1. + x * c - y * s) as f32, (x * s + y * c) as f32, 4.];
        if i == 0 {
            second_anchor = p;
        }
        text.push_str(&format!("v {} {} {}\n", p[0], p[1], p[2]));
    }
    text.push_str("f 4 3 2 1\nf 5 6 7 8\n");
    let source = import(&text);
    validate(&source).unwrap();
    let before = source.clone();
    let op = Operation::CurvedBridge {
        first: ring(&source, 0.),
        second: ring(&source, 4.),
        first_anchor: [0., -1., 0.],
        second_anchor,
        anchor_tolerance: 0.001,
        controls: [[1., 0., 1.], [1., 0., 3.]],
        segments: 4,
        bulge_scale: 1.,
        twist_radians: 0.,
    };
    let error = plan(&source, &op).unwrap_err().to_string();
    assert!(
        error.contains("dimension-relative f32 placement bound"),
        "{error}"
    );
    assert_eq!(source, before);
    // The coarse source-edge feature allows the very same original f64
    // midpoint target. Its actual tiny corresponding-profile edge does not.
    let low = source
        .vertices
        .values()
        .filter(|p| p[2] == 0.)
        .copied()
        .collect::<Vec<_>>();
    let high = source
        .vertices
        .values()
        .filter(|p| p[2] == 4.)
        .copied()
        .collect::<Vec<_>>();
    let error = low
        .iter()
        .zip(high)
        .map(|(a, b)| {
            let p = std::array::from_fn::<_, 3, _>(|k| (f64::from(a[k]) + f64::from(b[k])) / 2.);
            let represented = p.map(|v| v as f32);
            (0..3)
                .map(|k| (p[k] - f64::from(represented[k])).abs())
                .fold(0., f64::max)
        })
        .fold(0., f64::max);
    assert!(error <= 2e-6); // old min(source_edge, center_step) is at least one
    assert!(error > 1e-4 * 2e-6); // actual midpoint profile edge is about 1e-4
}

#[test]
fn resample_large_opposing_fields_uses_original_f64_weights_without_overflow() {
    let mut mesh = import("v 0 0 0\nv 3 0 0\nv 3 3 0\nv 0 3 0\nf 1 2 3 4\n");
    let id = *mesh.faces.keys().next().unwrap();
    let vertices = mesh.faces[&id].vertices.clone();
    mesh.faces.get_mut(&id).unwrap().corner_uvs = vec![
        [f32::MAX, 0.],
        [-f32::MAX, 0.],
        [f32::MAX, 0.],
        [-f32::MAX, 0.],
    ];
    let operation = Operation::ResampleBoundary {
        edges: ring(&mesh, 0.),
        seed: vertices[0],
        pins: vertices.clone(),
        count: 8,
    };
    let p = plan(&mesh, &operation).unwrap();
    let out = evaluate_reference(&p).unwrap();
    for (&v, uv) in out.faces[&id]
        .vertices
        .iter()
        .zip(&out.faces[&id].corner_uvs)
    {
        if !vertices.contains(&v) {
            assert_eq!(*uv, [0., 0.]);
        } else {
            assert_eq!(
                *uv,
                mesh.faces[&id].corner_uvs[vertices.iter().position(|q| *q == v).unwrap()]
            );
        }
    }
}
