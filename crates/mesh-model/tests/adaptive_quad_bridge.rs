use mesh_model::*;
use std::collections::{BTreeMap, BTreeSet};

fn circle(n: usize, radius: f32) -> Vec<[f32; 3]> {
    (0..n)
        .map(|i| {
            let angle = i as f64 * std::f64::consts::TAU / n as f64;
            [
                (angle.cos() * f64::from(radius)) as f32,
                (angle.sin() * f64::from(radius)) as f32,
                0.,
            ]
        })
        .collect()
}

fn fixture(n: usize, m: usize, obstacle: bool) -> PolyMesh {
    let mut points = circle(n, 1.)
        .into_iter()
        .chain(circle(m, 2.))
        .chain(circle(m, 3.))
        .collect::<Vec<_>>();
    let mut faces = vec![(0..n).collect::<Vec<_>>()];
    faces.extend((0..m).map(|i| vec![n + i, n + m + i, n + m + (i + 1) % m, n + (i + 1) % m]));
    if obstacle {
        let start = points.len();
        points.extend([[1.3, 0.1, 0.], [1.5, 0.1, 0.], [1.4, 0.3, 0.]]);
        faces.push(vec![start, start + 1, start + 2]);
    }
    let mut text = String::new();
    for [x, y, z] in points {
        text.push_str(&format!("v {x} {y} {z}\n"));
    }
    for f in faces {
        text.push_str(&format!(
            "f {}\n",
            f.iter()
                .map(|i| (i + 1).to_string())
                .collect::<Vec<_>>()
                .join(" ")
        ));
    }
    obj::import_obj(&text, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh
}

fn ring(mesh: &PolyMesh, radius: f32) -> Vec<EdgeId> {
    mesh.edges
        .iter()
        .filter_map(|(&id, e)| {
            e.vertices
                .iter()
                .all(|v| {
                    let p = mesh.vertices[v];
                    ((p[0] * p[0] + p[1] * p[1]).sqrt() - radius).abs() < 1e-5
                })
                .then_some(id)
        })
        .collect()
}

fn operation(mesh: &PolyMesh, reverse: bool, transition_starts: Vec<usize>) -> Operation {
    let (a, b) = if reverse { (2., 1.) } else { (1., 2.) };
    Operation::AdaptiveQuadBridge {
        first: ring(mesh, a),
        second: ring(mesh, b),
        params: Box::new(adaptive_quad_bridge::Params {
            first_anchor: [a, 0., 0.],
            second_anchor: [b, 0., 0.],
            anchor_tolerance: 0.001,
            transition_starts,
        }),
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
                    [(p[0] + 4.) / 8., (p[1] + 4.) / 8., 0.25, 1.]
                })
                .collect(),
        );
    }
    for e in mesh.edges.values_mut() {
        e.seam = true;
        e.crease = 0.375;
    }
}

fn area(mesh: &PolyMesh, faces: &[FaceId]) -> f64 {
    faces
        .iter()
        .map(|id| {
            let f = &mesh.faces[id];
            f.vertices
                .iter()
                .zip(f.vertices.iter().cycle().skip(1))
                .map(|(a, b)| {
                    let a = mesh.vertices[a];
                    let b = mesh.vertices[b];
                    (f64::from(a[0]) * f64::from(b[1]) - f64::from(a[1]) * f64::from(b[0])) / 2.
                })
                .sum::<f64>()
        })
        .sum()
}

fn incidence(mesh: &PolyMesh) -> BTreeMap<[VertexId; 2], Vec<(VertexId, VertexId)>> {
    let mut map = BTreeMap::<_, Vec<_>>::new();
    for f in mesh.faces.values() {
        for (i, j) in f.boundary_corner_pairs().unwrap() {
            let (a, b) = (f.vertices[i], f.vertices[j]);
            let mut pair = [a, b];
            pair.sort();
            map.entry(pair).or_default().push((a, b));
        }
    }
    map
}

#[test]
fn mixed_sectors_have_analytic_area_oriented_manifold_topology_and_retained_fields() {
    for (n, m) in [(8, 12), (10, 14), (12, 16), (8, 8), (8, 16)] {
        for reverse in [false, true] {
            let mut mesh = fixture(n, m, false);
            attributed(&mut mesh);
            let before = mesh.clone();
            let p = plan(&mesh, &operation(&mesh, reverse, vec![]))
                .unwrap_or_else(|e| panic!("{n}/{m} reverse={reverse}: {e}"));
            let out = evaluate_reference(&p).unwrap();
            validate(&out).unwrap();
            assert_eq!(mesh, before);
            let count = (m - n) / 2;
            assert_eq!(
                p.output_roles["bridge"].len(),
                if n == m { n } else { n + count + m }
            );
            assert_eq!(p.vertex_roles["inserted"].len(), if n == m { 0 } else { m });
            assert_eq!(p.vertex_roles["coarse_poles"].len(), count);
            assert_eq!(p.vertex_roles["fine_poles"].len(), count);
            let expected = 2. * m as f64 * (std::f64::consts::TAU / m as f64).sin()
                - 0.5 * n as f64 * (std::f64::consts::TAU / n as f64).sin();
            assert!((area(&out, &p.output_roles["bridge"]) - expected).abs() < 2e-6);
            assert_eq!(
                out.vertices.len() as isize - out.edges.len() as isize + out.faces.len() as isize,
                1
            );
            let incident = incidence(&out);
            assert_eq!(incident.values().filter(|v| v.len() == 1).count(), m);
            for uses in incident.values() {
                assert!([1, 2].contains(&uses.len()));
                if uses.len() == 2 {
                    assert_eq!(uses[0], (uses[1].1, uses[1].0));
                }
            }
            for (id, pos) in &mesh.vertices {
                assert_eq!(out.vertices[id], *pos);
            }
            for (id, f) in &mesh.faces {
                assert_eq!(out.faces[id], *f);
                assert_eq!(out.game_attributes.uv1[id], mesh.game_attributes.uv1[id]);
                assert_eq!(
                    out.game_attributes.colors[id],
                    mesh.game_attributes.colors[id]
                );
            }
            for (id, e) in &mesh.edges {
                assert_eq!(out.edges[id], *e);
            }
            for id in &p.output_roles["bridge"] {
                let f = &out.faces[id];
                assert_eq!(f.vertices.len(), 4);
                assert!(area(&out, &[*id]) > 0.);
                assert!(f.quad_diagonal.is_some());
                assert_eq!(f.material, 7);
                assert_eq!(f.shading, FaceShading::Smooth);
                assert_eq!(out.game_attributes.uv1[id], f.corner_uvs);
                assert_eq!(p.provenance[id].len(), m + 1);
                for (i, v) in f.vertices.iter().enumerate() {
                    let p = out.vertices[v];
                    let c = out.game_attributes.colors[id][i];
                    assert!((c[0] - (p[0] + 4.) / 8.).abs() < 1e-6);
                    assert!((c[1] - (p[1] + 4.) / 8.).abs() < 1e-6);
                    let prev = out.vertices[&f.vertices[(i + 3) % 4]];
                    let next = out.vertices[&f.vertices[(i + 1) % 4]];
                    let cross = (f64::from(prev[0]) - f64::from(p[0]))
                        * (f64::from(next[1]) - f64::from(p[1]))
                        - (f64::from(prev[1]) - f64::from(p[1]))
                            * (f64::from(next[0]) - f64::from(p[0]));
                    assert!(cross.abs() > 1e-8);
                }
            }
            for v in &p.vertex_roles["fine_poles"] {
                assert_eq!(
                    out.edges
                        .values()
                        .filter(|e| e.vertices.contains(v))
                        .count(),
                    3
                );
            }
            for (id, e) in &out.edges {
                if !mesh.edges.contains_key(id) {
                    assert!(e.seam);
                    assert_eq!(e.crease, 0.);
                }
            }
        }
    }
}

#[test]
fn odd_same_parity_loops_work_with_a_resolved_transition_feature() {
    let mut mesh = fixture(5, 7, false);
    let mut op = operation(&mesh, false, vec![]);
    for p in mesh.vertices.values_mut() {
        if (p[0] * p[0] + p[1] * p[1]).sqrt() < 1.01 {
            p[0] *= 0.5;
            p[1] *= 0.5;
        }
    }
    if let Operation::AdaptiveQuadBridge { params, .. } = &mut op {
        params.first_anchor = [0.5, 0., 0.];
    }
    let p = plan(&mesh, &op).unwrap();
    let out = evaluate_reference(&p).unwrap();
    validate(&out).unwrap();
    let expected =
        14. * (std::f64::consts::TAU / 7.).sin() - 0.625 * (std::f64::consts::TAU / 5.).sin();
    assert!((area(&out, &p.output_roles["bridge"]) - expected).abs() < 2e-6);
    assert_eq!(p.vertex_roles["coarse_poles"].len(), 1);
    assert_eq!(p.vertex_roles["fine_poles"].len(), 1);
    for (id, p) in &mesh.vertices {
        assert_eq!(out.vertices[id], *p);
    }
}

#[test]
fn authored_sector_starts_move_poles_without_moving_either_boundary() {
    let mesh = fixture(8, 12, false);
    let auto = plan(&mesh, &operation(&mesh, false, vec![])).unwrap();
    let authored = plan(&mesh, &operation(&mesh, false, vec![1, 5])).unwrap();
    assert_ne!(
        auto.vertex_roles["coarse_poles"],
        authored.vertex_roles["coarse_poles"]
    );
    let coarse = &authored.vertex_roles["first"];
    assert_eq!(
        authored.vertex_roles["coarse_poles"],
        vec![coarse[2], coarse[6]]
    );
    let out = evaluate_reference(&authored).unwrap();
    for (id, p) in &mesh.vertices {
        assert_eq!(out.vertices[id], *p);
    }
    // Input order is irrelevant to the anchored geometric phase.
    let unsorted = plan(&mesh, &operation(&mesh, false, vec![5, 1])).unwrap();
    assert_eq!(unsorted, authored);
}

#[test]
fn invalid_counts_sectors_correspondence_and_attachments_reject_atomically() {
    for (n, m) in [(8, 11), (4, 10), (3, 5), (8, 65)] {
        let mesh = fixture(n, m, false);
        let before = mesh.clone();
        assert!(plan(&mesh, &operation(&mesh, false, vec![])).is_err());
        assert_eq!(mesh, before);
    }
    let mesh = fixture(8, 12, false);
    for sectors in [
        vec![0],
        vec![0, 0],
        vec![0, 1],
        vec![0, 7],
        vec![0, 8],
        vec![usize::MAX, 1],
    ] {
        let before = mesh.clone();
        assert!(plan(&mesh, &operation(&mesh, false, sectors)).is_err());
        assert_eq!(mesh, before);
    }
    let mut op = operation(&mesh, false, vec![]);
    if let Operation::AdaptiveQuadBridge { params, .. } = &mut op {
        params.second_anchor = [-2., 0., 0.];
    }
    assert!(plan(&mesh, &op).is_err());
    let mut op = operation(&mesh, false, vec![]);
    if let Operation::AdaptiveQuadBridge { second, first, .. } = &mut op {
        *second = first.clone();
    }
    assert!(plan(&mesh, &op).is_err());
    let obstacle = fixture(8, 12, true);
    let before = obstacle.clone();
    assert!(plan(&obstacle, &operation(&obstacle, false, vec![])).is_err());
    assert_eq!(obstacle, before);
}

#[test]
fn incompatible_fields_invalid_controls_and_unrepresentable_placement_reject() {
    for mutation in 0..6 {
        let mut mesh = fixture(8, 12, false);
        attributed(&mut mesh);
        let mut op = operation(&mesh, false, vec![]);
        let id = *mesh.faces.keys().next().unwrap();
        match mutation {
            0 => mesh.faces.get_mut(&id).unwrap().material = 99,
            1 => {
                mesh.game_attributes.uv1.remove(&id);
            }
            2 => {
                let id = *mesh.faces.keys().nth(1).unwrap();
                mesh.game_attributes.colors.get_mut(&id).unwrap()[0][0] = 0.1;
            }
            3 => {
                if let Operation::AdaptiveQuadBridge { params, .. } = &mut op {
                    params.anchor_tolerance = f32::NAN;
                }
            }
            4 => {
                if let Operation::AdaptiveQuadBridge { params, .. } = &mut op {
                    params.first_anchor = [f32::INFINITY, 0., 0.];
                }
            }
            _ => {
                for p in mesh.vertices.values_mut() {
                    p[0] += 1e7;
                    p[1] += 1e7;
                }
                if let Operation::AdaptiveQuadBridge { params, .. } = &mut op {
                    for a in [&mut params.first_anchor, &mut params.second_anchor] {
                        a[0] += 1e7;
                        a[1] += 1e7;
                    }
                }
            }
        }
        let before = mesh.clone();
        assert!(plan(&mesh, &op).is_err(), "mutation {mutation}");
        assert_eq!(mesh, before);
    }
}

#[test]
fn budgets_precede_spatial_validation_and_roles_use_complete_endpoint_loops() {
    let mut mesh = fixture(8, 12, false);
    let op = operation(&mesh, false, vec![]);
    for i in 0..16385 {
        mesh.vertices.insert(VertexId(100000 + i), [f32::NAN; 3]);
    }
    assert!(
        plan(&mesh, &op)
            .unwrap_err()
            .to_string()
            .contains("source exceeds")
    );
    let mesh = fixture(8, 12, false);
    let p = plan(&mesh, &operation(&mesh, false, vec![])).unwrap();
    for (role, r) in [("first", 1.), ("second", 2.)] {
        let expected = ring(&mesh, r).into_iter().collect::<BTreeSet<_>>();
        assert_eq!(
            p.edge_roles[role].iter().copied().collect::<BTreeSet<_>>(),
            expected
        );
        let vertices = expected
            .iter()
            .flat_map(|id| mesh.edges[id].vertices)
            .collect::<BTreeSet<_>>();
        assert_eq!(
            p.vertex_roles[role]
                .iter()
                .copied()
                .collect::<BTreeSet<_>>(),
            vertices
        );
    }
}
