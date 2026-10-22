use mesh_model::*;
use std::collections::BTreeSet;

fn import(obj: &str) -> PolyMesh {
    obj::import_obj(obj, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh
}
fn rings(n: usize, levels: &[(f32, f32)], reverse: bool) -> PolyMesh {
    let mut xy = vec![];
    for i in 0..n {
        xy.push([-1. + 2. * i as f32 / n as f32, -1.]);
    }
    for i in 0..n {
        xy.push([1., -1. + 2. * i as f32 / n as f32]);
    }
    for i in 0..n {
        xy.push([1. - 2. * i as f32 / n as f32, 1.]);
    }
    for i in 0..n {
        xy.push([-1., 1. - 2. * i as f32 / n as f32]);
    }
    let mut obj = String::new();
    for &(r, z) in levels {
        for [x, y] in &xy {
            obj.push_str(&format!("v {} {} {z}\n", x * r, y * r));
        }
    }
    let m = xy.len();
    for layer in 0..levels.len() / 2 {
        for i in 0..m {
            let j = (i + 1) % m;
            let mut f = [
                2 * layer * m + i + 1,
                2 * layer * m + j + 1,
                (2 * layer + 1) * m + j + 1,
                (2 * layer + 1) * m + i + 1,
            ];
            if reverse {
                f.reverse();
            }
            obj.push_str(&format!("f {} {} {} {}\n", f[0], f[1], f[2], f[3]));
        }
    }
    import(&obj)
}
fn boundary(mesh: &PolyMesh, z: f32) -> Vec<EdgeId> {
    mesh.edges
        .iter()
        .filter_map(|(&id, e)| {
            e.vertices
                .iter()
                .all(|v| mesh.vertices[v][2] == z)
                .then_some(id)
        })
        .collect()
}
fn bridge(source: &PolyMesh, strength: [f32; 2], angle: f32) -> Operation {
    Operation::SurfaceMatchedBridge {
        first: boundary(source, 0.),
        second: boundary(source, 4.),
        params: SurfaceMatchedBridgeParameters {
            first_anchor: [-1., -1., 0.],
            second_anchor: [-1., -1., 4.],
            anchor_tolerance: 0.001,
            strength,
            segments: 8,
            max_boundary_angle_radians: angle,
        },
    }
}
fn fill(source: &PolyMesh, strength: f32, angle: f32) -> Operation {
    Operation::SurfaceMatchedFill {
        edges: boundary(source, 0.),
        params: SurfaceMatchedFillParameters {
            corners: [[-1., -1., 0.], [1., -1., 0.], [1., 1., 0.], [-1., 1., 0.]],
            anchor_tolerance: 0.001,
            projection_normal: [0., 0., 1.],
            strength,
            max_boundary_angle_radians: angle,
            material: 9,
        },
    }
}
fn exact_source(source: &PolyMesh, out: &PolyMesh) {
    for (id, p) in &source.vertices {
        assert_eq!(out.vertices[id], *p);
    }
    for (id, f) in &source.faces {
        assert_eq!(out.faces[id], *f);
    }
    for (id, e) in &source.edges {
        assert_eq!(out.edges[id], *e);
    }
    for (id, uv) in &source.game_attributes.uv1 {
        assert_eq!(out.game_attributes.uv1[id], *uv);
    }
    for (id, c) in &source.game_attributes.colors {
        assert_eq!(out.game_attributes.colors[id], *c);
    }
}
fn attributed(source: &mut PolyMesh) {
    for (&id, f) in &source.faces {
        source.game_attributes.uv1.insert(id, f.corner_uvs.clone());
        source
            .game_attributes
            .colors
            .insert(id, vec![[0.2, 0.4, 0.6, 1.]; f.vertices.len()]);
    }
    for e in source.edges.values_mut() {
        e.seam = true;
        e.crease = 0.25;
    }
}
#[test]
fn bridge_derives_symmetric_shoulder_from_adjacent_frustum_planes() {
    // Lower collar narrows upward; upper collar widens upward. Their outward
    // normals at corners are (+/-1,+/-1,+/-1)/sqrt(3).
    let source = rings(1, &[(1.5, -1.), (1., 0.), (1., 4.), (1.5, 5.)], false);
    let before = source.clone();
    let p = plan(&source, &bridge(&source, [1., 1.], 0.3)).unwrap();
    let out = evaluate_reference(&p).unwrap();
    assert_eq!(source, before);
    assert_eq!(p.output_roles["bridge"].len(), 32);
    assert_eq!(p.vertex_roles["inserted"].len(), 28);
    for id in &p.vertex_roles["ring_4"] {
        let [x, y, z] = out.vertices[id];
        assert!((x.abs() - 2. / 3.).abs() < 1e-6);
        assert!((y.abs() - 2. / 3.).abs() < 1e-6);
        assert_eq!(z, 2.);
    }
    exact_source(&source, &out);
    let linear =
        evaluate_reference(&plan(&source, &bridge(&source, [0., 0.], 0.6)).unwrap()).unwrap();
    assert!(
        linear
            .vertices
            .values()
            .filter(|p| p[2] == 2.)
            .all(|p| p[0].abs() == 1. && p[1].abs() == 1.)
    );
    // An unadjusted vertical wall disagrees with the .5-slope source by atan(.5).
    assert!(
        plan(&source, &bridge(&source, [0., 0.], 0.3))
            .unwrap_err()
            .to_string()
            .contains("sampled boundary angle")
    );
    validate(&out).unwrap();
}
#[test]
fn fill_derived_height_has_independent_center_and_source_attributes() {
    let mut source = rings(4, &[(2., -0.5), (1., 0.)], false);
    attributed(&mut source);
    let p = plan(&source, &fill(&source, 1., 0.01)).unwrap();
    let out = evaluate_reference(&p).unwrap();
    let center = p.vertex_roles["interior"]
        .iter()
        .map(|v| out.vertices[v])
        .find(|p| p[0] == 0. && p[1] == 0.)
        .unwrap();
    // Each side's inward derivative correction has height 1, hence four
    // Hermite bases at the center contribute 4*(1/2)*(1/2)^2 = 1/2.
    assert!((center[2] - 0.5).abs() < 1e-6);
    assert_eq!(p.output_roles["fill"].len(), 16);
    assert_eq!(p.vertex_roles["interior"].len(), 9);
    assert_eq!(p.edge_roles["boundary"].len(), 16);
    exact_source(&source, &out);
    for id in &p.output_roles["fill"] {
        assert_eq!(out.faces[id].material, 9);
        assert_eq!(out.game_attributes.uv1[id], out.faces[id].corner_uvs);
        assert_eq!(out.game_attributes.colors[id], vec![[1.; 4]; 4]);
        assert!(!p.provenance[id].is_empty());
    }
    // Independent normal oracle for the .5-slope apron. For every boundary
    // edge the source normal is (outward_x,outward_y,2)/sqrt(5).
    for edge in boundary(&source, 0.) {
        let pair = source.edges[&edge].vertices;
        let face = p.output_roles["fill"]
            .iter()
            .map(|id| &out.faces[id])
            .find(|f| pair.iter().all(|v| f.vertices.contains(v)))
            .unwrap();
        let triangles = if face.quad_diagonal == Some(QuadDiagonal::ZeroTwo) {
            [[0, 1, 2], [0, 2, 3]]
        } else {
            [[0, 1, 3], [1, 2, 3]]
        };
        let t = triangles
            .into_iter()
            .find(|t| {
                pair.iter()
                    .all(|v| t.iter().any(|i| face.vertices[*i] == *v))
            })
            .unwrap();
        let [a, b, c] = t.map(|i| out.vertices[&face.vertices[i]]);
        let ab = std::array::from_fn::<_, 3, _>(|k| f64::from(b[k] - a[k]));
        let ac = std::array::from_fn::<_, 3, _>(|k| f64::from(c[k] - a[k]));
        let n = [
            ab[1] * ac[2] - ab[2] * ac[1],
            ab[2] * ac[0] - ab[0] * ac[2],
            ab[0] * ac[1] - ab[1] * ac[0],
        ];
        let a = source.vertices[&pair[0]];
        let b = source.vertices[&pair[1]];
        let expected = [
            if a[0] == b[0] { f64::from(a[0]) } else { 0. },
            if a[1] == b[1] { f64::from(a[1]) } else { 0. },
            2.,
        ];
        let cosine = (0..3).map(|k| n[k] * expected[k]).sum::<f64>()
            / (n.iter().map(|v| v * v).sum::<f64>() * 5.).sqrt();
        assert!(cosine > 0.01f64.cos());
    }
    let flat = plan(&source, &fill(&source, 0., 0.5)).unwrap();
    let flat_mesh = evaluate_reference(&flat).unwrap();
    assert!(
        flat.vertex_roles["interior"]
            .iter()
            .all(|v| flat_mesh.vertices[v][2] == 0.)
    );
    assert!(
        plan(&source, &fill(&source, 0., 0.3))
            .unwrap_err()
            .to_string()
            .contains("sampled boundary angle")
    );
}
#[test]
fn invalid_controls_anchors_counts_grazing_planes_and_precision_reject_without_changes() {
    let source = rings(4, &[(2., -0.5), (1., 0.)], false);
    let before = source.clone();
    for strength in [-0.1, 2.1, f32::NAN] {
        assert!(plan(&source, &fill(&source, strength, 0.5)).is_err());
    }
    for angle in [0., -1., 2., f32::NAN] {
        assert!(plan(&source, &fill(&source, 1., angle)).is_err());
    }
    let mut op = fill(&source, 1., 1.4);
    if let Operation::SurfaceMatchedFill { params, .. } = &mut op {
        params.corners.swap(1, 3);
    }
    assert!(plan(&source, &op).is_err());
    let mut op = fill(&source, 1., 1.4);
    if let Operation::SurfaceMatchedFill { edges, .. } = &mut op {
        edges.push(edges[0]);
    }
    assert!(plan(&source, &op).is_err());
    let vertical = rings(4, &[(1., -1.), (1., 0.)], false);
    assert!(
        plan(&vertical, &fill(&vertical, 1., 1.4))
            .unwrap_err()
            .to_string()
            .contains("nonvertical")
    );
    let tiny = rings(1, &[(2., -0.5), (1., 0.)], false);
    assert!(plan(&tiny, &fill(&tiny, 1., 1.4)).is_err());
    let mut translated = source.clone();
    for p in translated.vertices.values_mut() {
        p[0] += 1e8;
    }
    assert!(plan(&translated, &fill(&translated, 1., 1.4)).is_err());
    assert_eq!(source, before);
    let source = rings(1, &[(1.5, -1.), (1., 0.), (1., 4.), (1.5, 5.)], false);
    let mut op = bridge(&source, [1., 1.], 0.3);
    if let Operation::SurfaceMatchedBridge { second, .. } = &mut op {
        second.pop();
    }
    assert!(plan(&source, &op).is_err());
    let mut distant = source.clone();
    for p in distant.vertices.values_mut() {
        p[0] += 100_000.;
    }
    let mut op = bridge(&distant, [1., 1.], 0.3);
    if let Operation::SurfaceMatchedBridge { params, .. } = &mut op {
        params.first_anchor[0] += 100_000.;
        params.second_anchor[0] += 100_000.;
    }
    assert!(
        plan(&distant, &op)
            .unwrap_err()
            .to_string()
            .contains("f32 placement")
    );
    let mut mixed = source.clone();
    let id = *source.faces.keys().next().unwrap();
    mixed
        .game_attributes
        .uv1
        .insert(id, source.faces[&id].corner_uvs.clone());
    assert!(plan(&mixed, &bridge(&mixed, [1., 1.], 0.3)).is_err());
}
#[test]
fn bridge_angle_oracle_uses_boundary_triangle_normals_and_all_endpoints_are_reused() {
    let mut source = rings(1, &[(1.5, -1.), (1., 0.), (1., 4.), (1.5, 5.)], false);
    attributed(&mut source);
    for face in source.faces.values_mut() {
        face.material = 7;
        face.shading = FaceShading::Smooth;
    }
    let p = plan(&source, &bridge(&source, [1., 1.], 0.3)).unwrap();
    let out = evaluate_reference(&p).unwrap();
    exact_source(&source, &out);
    for id in &p.output_roles["bridge"] {
        assert_eq!(out.faces[id].material, 7);
        assert_eq!(out.faces[id].shading, FaceShading::Smooth);
        assert_eq!(out.game_attributes.uv1[id], out.faces[id].corner_uvs);
        assert_eq!(out.game_attributes.colors[id], vec![[0.2, 0.4, 0.6, 1.]; 4]);
        assert_eq!(p.provenance[id].len(), 2);
    }
    let end_vertices = p.vertex_roles["first"]
        .iter()
        .chain(&p.vertex_roles["second"])
        .copied()
        .collect::<BTreeSet<_>>();
    assert_eq!(end_vertices.len(), 8);
    assert!(end_vertices.iter().all(|v| source.vertices.contains_key(v)));
    // Independently use the shared edge and opposite triangle point, without
    // calling planner normal utilities, to measure the first sampled shoulder.
    for e in boundary(&source, 0.) {
        let edge = &source.edges[&e];
        let face = p.output_roles["bridge"]
            .iter()
            .map(|id| &out.faces[id])
            .find(|f| edge.vertices.iter().all(|v| f.vertices.contains(v)))
            .unwrap();
        let a = out.vertices[&edge.vertices[0]];
        let b = out.vertices[&edge.vertices[1]];
        let c = out.vertices[face
            .vertices
            .iter()
            .find(|v| !edge.vertices.contains(v))
            .unwrap()];
        let ab = std::array::from_fn::<_, 3, _>(|k| f64::from(b[k] - a[k]));
        let ac = std::array::from_fn::<_, 3, _>(|k| f64::from(c[k] - a[k]));
        let n = [
            ab[1] * ac[2] - ab[2] * ac[1],
            ab[2] * ac[0] - ab[0] * ac[2],
            ab[0] * ac[1] - ab[1] * ac[0],
        ];
        let horizontal = (n[0] * n[0] + n[1] * n[1]).sqrt();
        let slope = (n[2] / horizontal).abs();
        assert!((slope.atan() - 0.5f64.atan()).abs() < 0.3);
    }
}
