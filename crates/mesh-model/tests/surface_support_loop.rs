use mesh_model::{
    variable_shell::{ShellPlacement, VariableShellParams},
    *,
};
use std::collections::BTreeSet;

fn fixture(warped: bool) -> (PolyMesh, Vec<EdgeId>, Vec<FaceId>) {
    let mut s = String::new();
    for r in [1., 2.] {
        for [x, y] in [[-r, -r], [r, -r], [r, r], [-r, r]] {
            s.push_str(&format!("v {x} {y} 0\n"));
        }
    }
    s.push_str("f 1 2 3 4\n");
    for i in 0..4 {
        let j = (i + 1) % 4;
        s.push_str(&format!("f {} {} {} {}\n", i + 1, i + 5, j + 5, j + 1));
    }
    let mut m = obj::import_obj(&s, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh;
    let root = m
        .faces
        .values()
        .next()
        .unwrap()
        .vertices
        .iter()
        .copied()
        .collect::<BTreeSet<_>>();
    let edges = m
        .edges
        .iter()
        .filter(|(_, e)| e.vertices.iter().all(|v| root.contains(v)))
        .map(|(&id, _)| id)
        .collect();
    let sides = m.faces.keys().skip(1).copied().collect::<Vec<_>>();
    if warped {
        let outer = m
            .vertices
            .keys()
            .filter(|v| !root.contains(v))
            .copied()
            .collect::<Vec<_>>();
        for (i, v) in outer.iter().enumerate() {
            m.vertices.get_mut(v).unwrap()[2] = if i % 2 == 0 { 0.4 } else { -0.4 };
        }
        for (i, f) in sides.iter().enumerate() {
            m.faces.get_mut(f).unwrap().quad_diagonal = Some(if i % 2 == 0 {
                QuadDiagonal::ZeroTwo
            } else {
                QuadDiagonal::OneThree
            });
        }
    }
    validate(&m).unwrap();
    (m, edges, sides)
}
fn op(edges: Vec<EdgeId>, side_faces: Vec<FaceId>, distance: f32) -> Operation {
    Operation::OffsetSurfaceEdgeLoop {
        edges,
        side_faces,
        distance,
        miter_limit: 4.,
    }
}
fn norm(v: [f64; 3]) -> f64 {
    v.into_iter().map(|v| v * v).sum::<f64>().sqrt()
}
fn minus(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|i| a[i] - b[i])
}
fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn area(m: &PolyMesh) -> f64 {
    m.faces
        .values()
        .map(|f| {
            face_triangles(m, f)
                .unwrap()
                .into_iter()
                .map(|t| {
                    let p = t.map(|i| m.vertices[&f.vertices[i]].map(f64::from));
                    norm(cross(minus(p[1], p[0]), minus(p[2], p[0]))) / 2.
                })
                .sum::<f64>()
        })
        .sum()
}

#[test]
fn planar_cut_has_known_distance_counts_and_exact_source_triangle_partitions() {
    let (m, e, s) = fixture(false);
    let before = m.clone();
    let p = plan(&m, &op(e, s.clone(), 0.25)).unwrap();
    let out = evaluate_reference(&p).unwrap();
    validate(&out).unwrap();
    assert_eq!(
        (
            out.vertices.len() - m.vertices.len(),
            out.faces.len() - m.faces.len(),
            out.edges.len() - m.edges.len()
        ),
        (8, 12, 20)
    );
    assert_eq!(p.edge_roles["root"].len(), 4);
    assert_eq!(p.edge_roles["loop"].len(), 8);
    assert_eq!(p.edge_roles["source_diagonals"].len(), 8);
    assert_eq!(p.vertex_roles["loop"].len(), 8);
    assert_eq!(p.output_roles["strip"].len(), 8);
    assert_eq!(p.output_roles["modified"].len(), 8);
    for v in &p.vertex_roles["loop"] {
        let q = out.vertices[v];
        assert_eq!(q[0].abs().max(q[1].abs()), 1.25);
        assert_eq!(q[2], 0.);
    }
    for role in ["strip", "modified"] {
        for id in &p.output_roles[role] {
            assert!(matches!(out.faces[id].vertices.len(), 3 | 4));
            assert_eq!(out.faces[id].quad_diagonal, None);
            assert!(s.contains(&p.provenance[id][0]));
        }
    }
    assert_eq!(area(&m), area(&out));
    assert!(out.game_attributes.uv1.is_empty());
    assert!(out.game_attributes.colors.is_empty());
    for (&id, face) in &m.faces {
        if !s.contains(&id) {
            assert_eq!(out.faces[&id], *face);
        }
    }
    assert_eq!(m, before);
    for (&id, q) in &m.vertices {
        assert_eq!(out.vertices[&id], *q);
    }
}

#[test]
fn explicit_warped_collar_preserves_source_surface_area_and_intrinsic_distance() {
    let (m, e, s) = fixture(true);
    let p = plan(&m, &op(e, s.clone(), 0.2)).unwrap();
    let out = evaluate_reference(&p).unwrap();
    assert!((area(&out) - area(&m)).abs() < 2e-6);
    // Each represented child remains on exactly one source triangle. The root
    // triangle's parallel samples have the independently known 3D line distance;
    // unfolding carries the other triangle across its diagonal isometrically.
    for owner in s {
        let f = &m.faces[&owner];
        let ts = face_triangles(&m, f).unwrap();
        let root = tallies(&m, f).0;
        let root_tri = ts
            .iter()
            .find(|t| root.iter().all(|v| t.iter().any(|&i| f.vertices[i] == *v)))
            .unwrap();
        let a = m.vertices[&root[0]].map(f64::from);
        let b = m.vertices[&root[1]].map(f64::from);
        let tangent = minus(b, a);
        let l = norm(tangent);
        let cp = root_tri
            .iter()
            .find(|&&i| !root.contains(&f.vertices[i]))
            .unwrap();
        let c = m.vertices[&f.vertices[*cp]].map(f64::from);
        let normal = cross(tangent, minus(c, a));
        let dot = |a: [f64; 3], b: [f64; 3]| (0..3).map(|k| a[k] * b[k]).sum::<f64>();
        let inward = cross(normal, tangent).map(|v| v / (norm(normal) * l));
        let diagonal = (0..4)
            .filter(|i| ts.iter().all(|t| t.contains(i)))
            .collect::<Vec<_>>();
        let u = m.vertices[&f.vertices[diagonal[0]]].map(f64::from);
        let v = m.vertices[&f.vertices[diagonal[1]]].map(f64::from);
        let diag = minus(v, u);
        let dl = norm(diag);
        let third = *root_tri.iter().find(|i| !diagonal.contains(i)).unwrap();
        let third = m.vertices[&f.vertices[third]].map(f64::from);
        let root_side = dot(cross(diag, minus(third, u)), normal).signum();
        let mut checked = 0;
        for id in p.output_roles["strip"]
            .iter()
            .chain(&p.output_roles["modified"])
        {
            if p.provenance[id] != vec![owner] {
                continue;
            }
            let child = &out.faces[id];
            let containing = ts
                .iter()
                .find(|t| {
                    let q = t.map(|i| m.vertices[&f.vertices[i]].map(f64::from));
                    let n = cross(minus(q[1], q[0]), minus(q[2], q[0]));
                    child.vertices.iter().all(|v| {
                        let d = minus(out.vertices[v].map(f64::from), q[0]);
                        (0..3).map(|k| d[k] * n[k]).sum::<f64>().abs() < norm(n) * 2e-6
                    })
                })
                .unwrap();
            for vertex in &child.vertices {
                if !p.vertex_roles["loop"].contains(vertex) {
                    continue;
                }
                let q = out.vertices[vertex].map(f64::from);
                let physical_distance = if containing == root_tri {
                    norm(cross(tangent, minus(q, a))) / l
                } else {
                    // Rigidly unfold the second source triangle around its shared
                    // diagonal, using line projections and perpendicular lengths.
                    let from_u = minus(q, u);
                    let along = dot(from_u, diag) / dl;
                    let perpendicular = norm(cross(diag, from_u)) / dl;
                    dot(minus(u, a), inward) + along * dot(diag, inward) / dl
                        - root_side * perpendicular * dot(diag, tangent) / (dl * l)
                };
                assert!(
                    (physical_distance - 0.2).abs() < 2e-6,
                    "distance={physical_distance}"
                );
                checked += 1;
            }
            // Cross products ensure the child lies on the original represented facet.
            assert!(norm(normal) > 0.);
        }
        assert_eq!(checked, 8);
    }
    // This surface is observably nonplanar and is not a fraction-of-rail cut.
    let fractions = p.vertex_roles["loop"]
        .iter()
        .filter_map(|v| {
            let q = out.vertices[v];
            let r = q[0].abs().max(q[1].abs());
            (q[0].abs() == q[1].abs()).then_some(r - 1.)
        })
        .collect::<Vec<_>>();
    assert!(fractions.iter().any(|v| (v - 0.2).abs() > 0.005));
}
fn tallies(m: &PolyMesh, f: &PolyFace) -> ([VertexId; 2], [VertexId; 2]) {
    let roots = f
        .vertices
        .iter()
        .copied()
        .filter(|v| m.vertices[v][0].abs().max(m.vertices[v][1].abs()) == 1.)
        .collect::<Vec<_>>();
    let far = f
        .vertices
        .iter()
        .copied()
        .filter(|v| !roots.contains(v))
        .collect::<Vec<_>>();
    ([roots[0], roots[1]], [far[0], far[1]])
}

#[test]
fn nonuniform_rails_use_physical_distance_and_order_is_irrelevant() {
    let (mut m, e, s) = fixture(false);
    // Unequal rail lengths, but all remain on the square-corner bisectors.
    for q in m.vertices.values_mut() {
        if q[0].abs() == 2. {
            let r = if q[0] * q[1] > 0. { 3. } else { 1.5 };
            q[0] = q[0].signum() * r;
            q[1] = q[1].signum() * r;
        }
    }
    validate(&m).unwrap();
    let a = op(e.clone(), s.clone(), 0.25);
    let mut er = e;
    er.reverse();
    let mut sr = s;
    sr.rotate_left(1);
    let pa = plan(&m, &a).unwrap();
    let pb = plan(&m, &op(er, sr, 0.25)).unwrap();
    assert_eq!(
        evaluate_reference(&pa).unwrap(),
        evaluate_reference(&pb).unwrap()
    );
    let out = evaluate_reference(&pa).unwrap();
    for v in &pa.vertex_roles["loop"] {
        let q = out.vertices[v];
        assert_eq!(q[0].abs().max(q[1].abs()), 1.25);
    }
}

#[test]
fn fields_are_source_triangle_affine_and_edge_policies_survive() {
    let (mut m, e, s) = fixture(true);
    let untouched = *m.faces.keys().next().unwrap();
    m.faces.get_mut(&untouched).unwrap().quad_diagonal = Some(QuadDiagonal::OneThree);
    for (&id, f) in &mut m.faces {
        f.material = id.0 as u32;
        f.shading = FaceShading::Smooth;
        f.corner_uvs = f
            .vertices
            .iter()
            .map(|v| {
                let q = m.vertices[v];
                [q[0] + 2. * q[2], q[1] - q[2]]
            })
            .collect();
        m.game_attributes.uv1.insert(
            id,
            f.vertices
                .iter()
                .map(|v| {
                    let q = m.vertices[v];
                    [q[0] * 3. + q[2], q[1] * 2.]
                })
                .collect(),
        );
        m.game_attributes.colors.insert(
            id,
            f.vertices
                .iter()
                .map(|v| {
                    let q = m.vertices[v];
                    [q[0] / 8. + 0.5, q[1] / 8. + 0.5, q[2] / 8. + 0.5, 1.]
                })
                .collect(),
        );
    }
    for edge in m.edges.values_mut() {
        edge.seam = true;
        edge.crease = 0.375;
    }
    let p = plan(&m, &op(e, s, 0.2)).unwrap();
    let out = evaluate_reference(&p).unwrap();
    assert_eq!(out.faces[&untouched], m.faces[&untouched]);
    assert_eq!(
        out.game_attributes.uv1[&untouched],
        m.game_attributes.uv1[&untouched]
    );
    assert_eq!(
        out.game_attributes.colors[&untouched],
        m.game_attributes.colors[&untouched]
    );
    for id in p.output_roles["strip"]
        .iter()
        .chain(&p.output_roles["modified"])
    {
        let f = &out.faces[id];
        let parent = &m.faces[&p.provenance[id][0]];
        assert_eq!(f.material, parent.material);
        assert_eq!(f.shading, parent.shading);
        for (i, v) in f.vertices.iter().enumerate() {
            let q = out.vertices[v];
            let expected = [q[0] + 2. * q[2], q[1] - q[2]];
            for (k, want) in expected.iter().enumerate() {
                assert!((f.corner_uvs[i][k] - want).abs() < 5e-7);
            }
            let expected = [q[0] * 3. + q[2], q[1] * 2.];
            for (k, want) in expected.iter().enumerate() {
                assert!((out.game_attributes.uv1[id][i][k] - want).abs() < 1e-6);
            }
            let expected = [q[0] / 8. + 0.5, q[1] / 8. + 0.5, q[2] / 8. + 0.5, 1.];
            for (k, want) in expected.iter().enumerate() {
                assert!((out.game_attributes.colors[id][i][k] - want).abs() < 1e-6);
            }
        }
    }
    let new = p.edge_roles["loop"]
        .iter()
        .chain(&p.edge_roles["source_diagonals"])
        .copied()
        .collect::<BTreeSet<_>>();
    for (&id, edge) in &out.edges {
        if new.contains(&id) {
            assert!(!edge.seam);
            assert_eq!(edge.crease, 0.);
        } else {
            assert!(edge.seam);
            assert_eq!(edge.crease, 0.375);
        }
    }
}

#[test]
fn malformed_incompatible_and_collapsed_inputs_reject_atomically() {
    let (m, e, s) = fixture(true);
    let before = m.clone();
    for d in [0., -0.1, f32::NAN, f32::INFINITY, 2.] {
        assert!(plan(&m, &op(e.clone(), s.clone(), d)).is_err());
    }
    for k in 0..7 {
        let mut e = e.clone();
        let mut s = s.clone();
        match k {
            0 => {
                e.pop();
            }
            1 => e[0] = e[1],
            2 => e[0] = EdgeId(u64::MAX),
            3 => {
                s.pop();
            }
            4 => s[0] = s[1],
            5 => s[0] = FaceId(u64::MAX),
            _ => s[0] = *m.faces.keys().next().unwrap(),
        };
        assert!(plan(&m, &op(e, s, 0.2)).is_err());
    }
    let mut incompatible = m.clone();
    let id = *incompatible.faces.keys().nth(1).unwrap();
    incompatible.faces.get_mut(&id).unwrap().quad_diagonal = Some(QuadDiagonal::OneThree);
    assert!(
        plan(&incompatible, &op(e.clone(), s.clone(), 0.2))
            .unwrap_err()
            .to_string()
            .contains("incompatible")
    );
    let mut limited = op(e, s, 0.2);
    if let Operation::OffsetSurfaceEdgeLoop { miter_limit, .. } = &mut limited {
        *miter_limit = 1.;
    }
    assert!(plan(&m, &limited).is_err());
    assert_eq!(m, before);
}

#[test]
fn final_feature_precision_and_resource_budgets_reject_before_publication() {
    let (m, e, s) = fixture(false);
    for (translation, d) in [
        (1_000_000., 0.1),
        (0., f32::MIN_POSITIVE),
        (1000., 1. - 1. / 262144.),
    ] {
        let mut mesh = m.clone();
        for q in mesh.vertices.values_mut() {
            q[0] += translation;
        }
        let before = mesh.clone();
        assert!(plan(&mesh, &op(e.clone(), s.clone(), d)).is_err());
        assert_eq!(mesh, before);
    }
    let mut mesh = m.clone();
    let mut f = mesh.faces.values().next().unwrap().clone();
    f.vertices = vec![VertexId(1); 64];
    f.corner_uvs = vec![[0.; 2]; 64];
    for i in 0..300 {
        mesh.faces.insert(FaceId(10000 + i), f.clone());
    }
    assert!(
        plan(&mesh, &op(e, s, 0.2))
            .unwrap_err()
            .to_string()
            .contains("16384 triangles")
    );
}

#[test]
fn faceted_cylinder_offsets_at_known_axial_distance_and_shells_as_mixed_polygons() {
    let mut text = String::new();
    for z in [0., 1., 2.] {
        for i in 0..8 {
            let theta = i as f64 * std::f64::consts::TAU / 8.;
            text.push_str(&format!("v {} {} {z}\n", theta.cos(), theta.sin()));
        }
    }
    for r in 0..2 {
        for i in 0..8 {
            let j = (i + 1) % 8;
            text.push_str(&format!(
                "f {} {} {} {}\n",
                r * 8 + i + 1,
                r * 8 + j + 1,
                (r + 1) * 8 + j + 1,
                (r + 1) * 8 + i + 1
            ));
        }
    }
    let m = obj::import_obj(&text, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh;
    let edges = m
        .edges
        .iter()
        .filter(|(_, e)| e.vertices.iter().all(|v| m.vertices[v][2] == 1.))
        .map(|(&id, _)| id)
        .collect();
    let sides = m
        .faces
        .iter()
        .filter(|(_, f)| f.vertices.iter().all(|v| m.vertices[v][2] <= 1.))
        .map(|(&id, _)| id)
        .collect();
    let p = plan(&m, &op(edges, sides, 0.25)).unwrap();
    let out = evaluate_reference(&p).unwrap();
    for v in &p.vertex_roles["loop"] {
        assert_eq!(out.vertices[v][2], 0.75);
    }
    assert!((area(&out) - area(&m)).abs() < 1e-6);
    let faces = out.faces.keys().copied().collect::<Vec<_>>();
    let shell = plan(
        &out,
        &Operation::VariableShell {
            faces: faces.clone(),
            params: VariableShellParams {
                thickness: 0.05,
                placement: ShellPlacement::Inward,
                weights: vec![],
            },
        },
    )
    .unwrap();
    let closed = evaluate_reference(&shell).unwrap();
    validate(&closed).unwrap();
    // Every logical edge has two oppositely oriented incident faces after shelling.
    let mut incidence = std::collections::BTreeMap::<[VertexId; 2], (usize, i32)>::new();
    for f in closed.faces.values() {
        for (i, j) in f.boundary_corner_pairs().unwrap() {
            let pair = [f.vertices[i], f.vertices[j]];
            let sorted = if pair[0] < pair[1] {
                pair
            } else {
                [pair[1], pair[0]]
            };
            let item = incidence.entry(sorted).or_default();
            item.0 += 1;
            item.1 += if pair == sorted { 1 } else { -1 };
        }
    }
    assert!(incidence.values().all(|v| *v == (2, 0)));
    // Partitions include triangles, so a quad-only continuation has a clear error.
    assert!(out.faces.values().any(|f| f.vertices.len() == 3));
    let error = plan(
        &out,
        &Operation::QuadShell {
            faces,
            params: quad_shell::QuadShellParams {
                thickness: 0.05,
                placement: ShellPlacement::Inward,
                weights: vec![],
            },
        },
    )
    .unwrap_err();
    assert!(error.to_string().contains("four-corner"));
}

#[test]
fn reversed_winding_and_oblique_placement_keep_intrinsic_distance() {
    let (mut m, e, s) = fixture(false);
    for f in m.faces.values_mut() {
        f.vertices.reverse();
        f.corner_uvs.reverse();
    }
    for q in m.vertices.values_mut() {
        let y = q[1];
        q[1] = 0.6 * y;
        q[2] = 0.8 * y;
    }
    let p = plan(&m, &op(e, s, 0.25)).unwrap();
    let out = evaluate_reference(&p).unwrap();
    for v in &p.vertex_roles["loop"] {
        let q = out.vertices[v];
        let y = q[1] * 0.6 + q[2] * 0.8;
        assert!((q[0].abs().max(y.abs()) - 1.25).abs() < 1e-6);
        assert!((q[1] * 0.8 - q[2] * 0.6).abs() < 1e-6);
    }
    assert!((area(&m) - area(&out)).abs() < 1e-6);
}
