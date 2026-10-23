use mesh_model::{quad_junction::*, *};
use std::collections::BTreeSet;

fn grid() -> PolyMesh {
    let mut text = String::new();
    for y in 0..5 {
        for x in 0..5 {
            text.push_str(&format!("v {x} {y} 0\n"));
        }
    }
    for y in 0..4 {
        for x in 0..4 {
            let a = y * 5 + x + 1;
            text.push_str(&format!("f {a} {} {} {}\n", a + 1, a + 6, a + 5));
        }
    }
    let mut mesh = obj::import_obj(&text, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh;
    for (&id, f) in &mut mesh.faces {
        f.material = 7;
        f.shading = FaceShading::Smooth;
        f.corner_uvs = f
            .vertices
            .iter()
            .map(|v| [mesh.vertices[v][0] / 4., mesh.vertices[v][1] / 4.])
            .collect();
        mesh.game_attributes.uv1.insert(
            id,
            f.corner_uvs.iter().map(|p| p.map(|x| x * 0.5)).collect(),
        );
        mesh.game_attributes.colors.insert(
            id,
            f.corner_uvs
                .iter()
                .map(|p| [p[0], p[1], 0.25, 1.])
                .collect(),
        );
    }
    mesh
}
fn points() -> Vec<[f32; 3]> {
    let mut p = vec![];
    p.extend((0..4).map(|x| [x as f32, 0., 0.]));
    p.extend((0..4).map(|y| [4., y as f32, 0.]));
    p.extend((1..=4).rev().map(|x| [x as f32, 4., 0.]));
    p.extend((1..=4).rev().map(|y| [0., y as f32, 0.]));
    for y in 1..4 {
        for x in 1..4 {
            p.push([x as f32, y as f32, 0.]);
        }
    }
    p
}
fn patch(topology: QuadJunctionTopology) -> QuadJunctionPatch {
    let q = topology.quads(16).unwrap();
    let mut neighbors = vec![BTreeSet::new(); 25];
    for f in &q {
        for i in 0..4 {
            let a = f[i] as usize;
            let b = f[(i + 1) % 4] as usize;
            neighbors[a].insert(b);
            neighbors[b].insert(a);
        }
    }
    let mut p = points()
        .iter()
        .map(|p| p.map(f64::from))
        .collect::<Vec<_>>();
    // Independent geometric guides: solve the explicit fixed-boundary graph's
    // harmonic coordinates, without asking the kernel to infer any topology.
    for _ in 0..500 {
        for i in 16..25 {
            p[i] = std::array::from_fn(|k| {
                neighbors[i].iter().map(|&j| p[j][k]).sum::<f64>() / neighbors[i].len() as f64
            });
        }
    }
    QuadJunctionPatch {
        boundary_anchor: [0., 0., 0.],
        anchor_tolerance: 1e-4,
        interior_points: p[16..].iter().map(|p| p.map(|x| x as f32)).collect(),
        topology,
        reference: None,
    }
}
fn area(m: &PolyMesh) -> f64 {
    m.faces
        .values()
        .map(|f| {
            (0..4)
                .map(|i| {
                    let a = m.vertices[&f.vertices[i]];
                    let b = m.vertices[&f.vertices[(i + 1) % 4]];
                    f64::from(a[0]) * f64::from(b[1]) - f64::from(b[0]) * f64::from(a[1])
                })
                .sum::<f64>()
                * 0.5
        })
        .sum()
}
fn check(source: &PolyMesh, p: &OperationPlan) {
    let mesh = evaluate_reference(p).unwrap();
    validate(&mesh).unwrap();
    assert_eq!(
        (mesh.vertices.len(), mesh.edges.len(), mesh.faces.len()),
        (25, 40, 16)
    );
    assert_eq!(
        mesh.vertices.len() as isize - mesh.edges.len() as isize + mesh.faces.len() as isize,
        1
    );
    assert!((area(&mesh) - 16.).abs() < 1e-6);
    assert_eq!(p.vertex_roles["poles_3"].len(), 2);
    assert_eq!(p.vertex_roles["poles_5"].len(), 2);
    for (name, n) in [("poles_3", 3), ("poles_5", 5)] {
        for v in &p.vertex_roles[name] {
            assert_eq!(
                mesh.edges
                    .values()
                    .filter(|e| e.vertices.contains(v))
                    .count(),
                n
            );
        }
    }
    let boundary = p.vertex_roles["boundary"]
        .iter()
        .copied()
        .collect::<BTreeSet<_>>();
    for v in &boundary {
        assert_eq!(source.vertices[v], mesh.vertices[v]);
    }
    for e in &p.edge_roles["boundary"] {
        assert_eq!(source.edges[e], mesh.edges[e]);
    }
    for id in source.faces.keys() {
        assert!(!mesh.faces.contains_key(id));
    }
    for v in source.vertices.keys().filter(|v| !boundary.contains(v)) {
        assert!(!mesh.vertices.contains_key(v));
    }
    for (&id, f) in &mesh.faces {
        assert_eq!(f.material, 7);
        assert_eq!(f.shading, FaceShading::Smooth);
        assert_eq!(p.provenance[&id].len(), 16);
        for (i, v) in f.vertices.iter().enumerate() {
            let xyz = mesh.vertices[v];
            assert!((f.corner_uvs[i][0] - xyz[0] / 4.).abs() < 2e-6);
            assert!((f.corner_uvs[i][1] - xyz[1] / 4.).abs() < 2e-6);
            assert_eq!(
                mesh.game_attributes.uv1[&id][i],
                f.corner_uvs[i].map(|x| x * 0.5)
            );
            assert_eq!(
                mesh.game_attributes.colors[&id][i],
                [f.corner_uvs[i][0], f.corner_uvs[i][1], 0.25, 1.]
            );
        }
    }
}
#[test]
fn presets_insert_and_relocate_poles_preserving_disk_area_and_fields() {
    let mut mesh = grid();
    let boundary_ids = mesh
        .edges
        .iter()
        .filter_map(|(&id, e)| {
            (mesh
                .faces
                .values()
                .filter(|f| e.vertices.iter().all(|v| f.vertices.contains(v)))
                .count()
                == 1)
                .then_some(id)
        })
        .collect::<Vec<_>>();
    for id in boundary_ids {
        let e = mesh.edges.get_mut(&id).unwrap();
        e.seam = true;
        e.crease = 0.4;
    }
    let p = build(
        &mesh,
        &mesh.faces.keys().copied().collect::<Vec<_>>(),
        &patch(QuadJunctionTopology::HorizontalPoleQuartet {}),
    )
    .unwrap();
    check(&mesh, &p);
    let first = evaluate_reference(&p).unwrap();
    let second = build(
        &first,
        &first.faces.keys().copied().collect::<Vec<_>>(),
        &patch(QuadJunctionTopology::VerticalPoleQuartet {}),
    )
    .unwrap();
    check(&first, &second);
    let a = p.vertex_roles["poles_3"]
        .iter()
        .map(|v| p.topology.vertices[v])
        .collect::<Vec<_>>();
    let b = second.vertex_roles["poles_3"]
        .iter()
        .map(|v| second.topology.vertices[v])
        .collect::<Vec<_>>();
    assert_ne!(a, b);
}
#[test]
fn authored_topology_and_optional_projection_are_explicit() {
    let mesh = grid();
    let faces = mesh.faces.keys().copied().collect::<Vec<_>>();
    let mut p = patch(QuadJunctionTopology::HorizontalPoleQuartet {});
    p.topology = QuadJunctionTopology::Authored {
        quads: p.topology.quads(16).unwrap(),
    };
    for p in &mut p.interior_points {
        p[2] = 0.2;
    }
    p.reference = Some(character_topology::ReferenceSurface {
        mesh: mesh.clone(),
        faces: faces.clone(),
        max_distance: 0.3,
    });
    let result = build(&mesh, &faces, &p).unwrap();
    check(&mesh, &result);
    assert!(result.topology.vertices.values().all(|p| p[2] == 0.));
    p.reference.as_mut().unwrap().max_distance = 0.1;
    assert!(build(&mesh, &faces, &p).is_err());
}
#[test]
fn unsafe_fields_marked_edges_bad_graphs_and_geometry_reject_without_mutation() {
    let base = grid();
    let faces = base.faces.keys().copied().collect::<Vec<_>>();
    let valid = patch(QuadJunctionTopology::HorizontalPoleQuartet {});
    let mut seam = base.clone();
    let edge = *seam
        .edges
        .iter()
        .find(|(_, e)| {
            seam.faces
                .values()
                .filter(|f| e.vertices.iter().all(|v| f.vertices.contains(v)))
                .count()
                == 2
        })
        .unwrap()
        .0;
    seam.edges.get_mut(&edge).unwrap().seam = true;
    let mut uv = base.clone();
    uv.faces.get_mut(&faces[5]).unwrap().corner_uvs[0][0] += 0.1;
    let mut color = base.clone();
    color.game_attributes.colors.get_mut(&faces[5]).unwrap()[0][0] += 0.1;
    let mut channel = base.clone();
    channel.game_attributes.uv1.remove(&faces[0]);
    for mesh in [seam, uv, color, channel] {
        let saved = mesh.clone();
        assert!(build(&mesh, &faces, &valid).is_err());
        assert_eq!(mesh, saved);
    }
    let mut bad = vec![];
    let mut p = valid.clone();
    p.interior_points[0] = [10., 10., 0.];
    bad.push(p);
    let mut p = valid.clone();
    p.interior_points[0] = p.interior_points[1];
    bad.push(p);
    let mut p = valid.clone();
    let mut q = p.topology.quads(16).unwrap();
    q[0][0] = 50;
    p.topology = QuadJunctionTopology::Authored { quads: q };
    bad.push(p);
    let mut p = valid.clone();
    let mut q = p.topology.quads(16).unwrap();
    q.pop();
    p.topology = QuadJunctionTopology::Authored { quads: q };
    bad.push(p);
    let mut p = valid.clone();
    p.boundary_anchor = [0.5, 0., 0.];
    p.anchor_tolerance = 1.;
    bad.push(p);
    let mut p = valid.clone();
    p.interior_points.push([2., 2., 0.]);
    bad.push(p);
    let saved = base.clone();
    for p in bad {
        assert!(build(&base, &faces, &p).is_err());
        assert_eq!(base, saved);
    }
    assert!(build(&base, &[faces[0], faces[15]], &valid).is_err());
    let mut duplicate = faces.clone();
    duplicate.push(faces[0]);
    assert!(build(&base, &duplicate, &valid).is_err());
}
#[test]
fn attached_disk_retains_untouched_outside_faces_and_vertices() {
    // Split a larger face around the original disk by appending one quad to a
    // boundary edge through OBJ, then reapply continuous fields explicitly.
    let mut text = String::new();
    for y in 0..5 {
        for x in 0..5 {
            text.push_str(&format!("v {x} {y} 0\n"));
        }
    }
    text.push_str("v 5 0 0\nv 5 1 0\n");
    for y in 0..4 {
        for x in 0..4 {
            let a = y * 5 + x + 1;
            text.push_str(&format!("f {a} {} {} {}\n", a + 1, a + 6, a + 5));
        }
    }
    text.push_str("f 5 26 27 10\n");
    let mut mesh = obj::import_obj(&text, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh;
    for f in mesh.faces.values_mut() {
        f.corner_uvs = f
            .vertices
            .iter()
            .map(|v| [mesh.vertices[v][0] / 4., mesh.vertices[v][1] / 4.])
            .collect();
    }
    let faces = mesh.faces.keys().take(16).copied().collect::<Vec<_>>();
    let outside = *mesh.faces.keys().last().unwrap();
    let old = mesh.faces[&outside].clone();
    let p = build(
        &mesh,
        &faces,
        &patch(QuadJunctionTopology::HorizontalPoleQuartet {}),
    )
    .unwrap();
    assert_eq!(p.topology.faces[&outside], old);
    assert_eq!(p.topology.faces.len(), 17);
    validate(&p.topology).unwrap();
}
#[test]
fn unknown_template_fields_reject() {
    assert!(
        serde_json::from_value::<QuadJunctionTopology>(
            serde_json::json!({"kind":"horizontal_pole_quartet","quads":[]})
        )
        .is_err()
    );
}

#[test]
fn authored_six_valence_pole_rejects_even_when_source_is_a_valid_disk() {
    let mut text = "v 0 0 0\n".to_owned();
    for i in 0..12 {
        let angle = i as f64 * std::f64::consts::PI / 6.;
        let radius = if i % 2 == 0 { 1. } else { 1.5 };
        text.push_str(&format!(
            "v {} {} 0\n",
            radius * angle.cos(),
            radius * angle.sin()
        ));
    }
    for i in 0..6 {
        text.push_str(&format!(
            "f 1 {} {} {}\n",
            2 + 2 * i,
            3 + 2 * i,
            2 + (2 * i + 2) % 12
        ));
    }
    let mesh = obj::import_obj(&text, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh;
    validate(&mesh).unwrap();
    let patch = QuadJunctionPatch {
        boundary_anchor: [1., 0., 0.],
        anchor_tolerance: 1e-4,
        interior_points: vec![[0., 0., 0.]],
        topology: QuadJunctionTopology::Authored {
            quads: (0..6)
                .map(|i| [12, 2 * i, 2 * i + 1, (2 * i + 2) % 12])
                .collect(),
        },
        reference: None,
    };
    let err = build(
        &mesh,
        &mesh.faces.keys().copied().collect::<Vec<_>>(),
        &patch,
    )
    .unwrap_err();
    assert!(err.to_string().contains("valence"), "{err}");
}

#[test]
fn finite_guides_with_unresolved_local_f32_scale_reject() {
    let mut mesh = grid();
    let mut p = patch(QuadJunctionTopology::HorizontalPoleQuartet {});
    // f32 stores these coordinates, but their distance from the origin is
    // outside the accepted ratio to the thinnest resulting triangle altitude.
    for point in mesh.vertices.values_mut() {
        point[2] = 1e9;
    }
    for point in &mut p.interior_points {
        point[2] = 1e9;
    }
    p.boundary_anchor[2] = 1e9;
    let saved = mesh.clone();
    let err = build(&mesh, &mesh.faces.keys().copied().collect::<Vec<_>>(), &p).unwrap_err();
    assert!(err.to_string().contains("f32"), "{err}");
    assert_eq!(mesh, saved);
}

#[test]
fn curved_existing_quad_disk_keeps_spatial_boundary_and_projects_only_guides() {
    let mut mesh = grid();
    for p in mesh.vertices.values_mut() {
        p[2] = 0.03 * ((p[0] - 2.).powi(2) + (p[1] - 2.).powi(2));
    }
    // Separable sampled heights keep each source grid cell planar. This is a
    // curved faceted cage, while generated cross-cell quads store diagonals.
    validate(&mesh).unwrap();
    let faces = mesh.faces.keys().copied().collect::<Vec<_>>();
    let mut params = patch(QuadJunctionTopology::HorizontalPoleQuartet {});
    params.boundary_anchor = [0., 0., 0.24];
    let sampled_height = |x: f32| {
        let a = x.floor();
        0.03 * ((a - 2.).powi(2) + (2. * a - 3.) * (x - a))
    };
    for p in &mut params.interior_points {
        p[2] = sampled_height(p[0]) + sampled_height(p[1]) + 0.01;
    }
    params.reference = Some(character_topology::ReferenceSurface {
        mesh: mesh.clone(),
        faces: faces.clone(),
        max_distance: 0.02,
    });
    let p = build(&mesh, &faces, &params).unwrap();
    let out = evaluate_reference(&p).unwrap();
    validate(&out).unwrap();
    assert_eq!(
        (out.vertices.len(), out.edges.len(), out.faces.len()),
        (25, 40, 16)
    );
    assert_eq!(p.vertex_roles["poles_3"].len(), 2);
    assert_eq!(p.vertex_roles["poles_5"].len(), 2);
    for v in &p.vertex_roles["boundary"] {
        assert_eq!(out.vertices[v], mesh.vertices[v]);
    }
    assert!(out.faces.values().all(|f| f.quad_diagonal.is_some()));
    let points = p.vertex_roles["interior"]
        .iter()
        .map(|v| out.vertices[v])
        .collect::<Vec<_>>();
    let reference = params.reference.as_ref().unwrap();
    let hits = character_topology::inspect_retopo_projection(reference, &points).unwrap();
    for (point, hit) in points.iter().zip(hits.samples) {
        let hit = hit.unwrap();
        assert!(
            (0..3)
                .map(|k| (f64::from(point[k]) - hit.point[k]).powi(2))
                .sum::<f64>()
                .sqrt()
                < 1e-6
        );
    }
}

#[test]
fn solved_presets_are_harmonic_and_keep_exact_boundary() {
    for topology in [
        solved_quad_junction::Topology::HorizontalPoleQuartet {},
        solved_quad_junction::Topology::VerticalPoleQuartet {},
    ] {
        let source = grid();
        let faces = source.faces.keys().copied().collect::<Vec<_>>();
        let params = solved_quad_junction::Params {
            boundary_anchor: [0., 0., 0.],
            anchor_tolerance: 1e-4,
            topology,
            iterations: 512,
            tolerance: 1e-6,
            reference: None,
        };
        let p = solved_quad_junction::build(&source, &faces, &params).unwrap();
        check(&source, &p);
        let mesh = evaluate_reference(&p).unwrap();
        assert_eq!(
            p,
            solved_quad_junction::build(&source, &faces, &params).unwrap()
        );
        for v in &p.vertex_roles["boundary"] {
            assert_eq!(mesh.vertices[v], source.vertices[v]);
        }
        for v in &p.vertex_roles["interior"] {
            let adjacent = mesh
                .edges
                .values()
                .filter(|e| e.vertices.contains(v))
                .map(|e| {
                    if e.vertices[0] == *v {
                        e.vertices[1]
                    } else {
                        e.vertices[0]
                    }
                })
                .collect::<Vec<_>>();
            for k in 0..3 {
                let avg = adjacent
                    .iter()
                    .map(|j| f64::from(mesh.vertices[j][k]))
                    .sum::<f64>()
                    / adjacent.len() as f64;
                assert!(
                    (f64::from(mesh.vertices[v][k]) - avg).abs() <= f64::from(params.tolerance)
                );
            }
        }
        let mut bad = params.clone();
        bad.iterations = 1;
        assert!(solved_quad_junction::build(&source, &faces, &bad).is_err());
        bad.iterations = 4096;
        bad.tolerance = 1e-12;
        // f64 iterations can converge while represented f32 positions cannot
        // certify the requested residual; reject instead of overstating fit.
        assert!(solved_quad_junction::build(&source, &faces, &bad).is_err());
    }
}

#[test]
fn solved_curved_boundary_and_reference_are_bounded() {
    let mut source = grid();
    // A shallow spherical chart: explicit supported warped quads.
    for p in source.vertices.values_mut() {
        p[2] = 100. - (10000. - (p[0] - 2.).powi(2) - (p[1] - 2.).powi(2)).sqrt();
    }
    for f in source.faces.values_mut() {
        f.quad_diagonal = Some(QuadDiagonal::ZeroTwo);
    }
    validate(&source).unwrap();
    let faces = source.faces.keys().copied().collect::<Vec<_>>();
    let mut params = solved_quad_junction::Params {
        boundary_anchor: source.vertices[&VertexId(1)],
        anchor_tolerance: 1e-4,
        topology: solved_quad_junction::Topology::HorizontalPoleQuartet {},
        iterations: 512,
        tolerance: 1e-6,
        reference: None,
    };
    let p = solved_quad_junction::build(&source, &faces, &params).unwrap();
    let mesh = evaluate_reference(&p).unwrap();
    validate(&mesh).unwrap();
    for v in &p.vertex_roles["boundary"] {
        assert_eq!(source.vertices[v], mesh.vertices[v]);
    }
    params.reference = Some(character_topology::ReferenceSurface {
        mesh: source.clone(),
        faces: faces.clone(),
        max_distance: 0.2,
    });
    let projected = solved_quad_junction::build(&source, &faces, &params).unwrap();
    validate(&evaluate_reference(&projected).unwrap()).unwrap();
    params.reference.as_mut().unwrap().max_distance = 1e-9;
    assert!(solved_quad_junction::build(&source, &faces, &params).is_err());
}

#[test]
fn pole_relocation_moves_pair_with_fixed_surface_and_boundary() {
    let mut obj = String::new();
    for y in -1..=5 {
        for x in -1..=5 {
            obj.push_str(&format!("v {x} {y} 0\n"));
        }
    }
    for y in 0..6 {
        for x in 0..6 {
            let a = y * 7 + x + 1;
            obj.push_str(&format!("f {a} {} {} {}\n", a + 1, a + 8, a + 7));
        }
    }
    let mut source = obj::import_obj(&obj, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh;
    for (&id, face) in &mut source.faces {
        face.material = 7;
        face.shading = FaceShading::Smooth;
        face.corner_uvs = face
            .vertices
            .iter()
            .map(|v| [source.vertices[v][0] / 6., source.vertices[v][1] / 6.])
            .collect();
        source
            .game_attributes
            .uv1
            .insert(id, face.corner_uvs.clone());
        source.game_attributes.colors.insert(
            id,
            face.corner_uvs
                .iter()
                .map(|p| [0.5 + p[0] * 0.25, 0.5 + p[1] * 0.25, 0.25, 1.])
                .collect(),
        );
    }
    let selected: Vec<_> = source
        .faces
        .iter()
        .filter(|(_, f)| {
            f.vertices.iter().all(|v| {
                let p = source.vertices[v];
                p[0] >= 0. && p[0] <= 4. && p[1] >= 0. && p[1] <= 4.
            })
        })
        .map(|(&id, _)| id)
        .collect();
    let mut mesh = quad_junction::build(
        &source,
        &selected,
        &patch(QuadJunctionTopology::HorizontalPoleQuartet {}),
    )
    .unwrap()
    .topology;
    for point in mesh.vertices.values_mut() {
        if *point == [0., 1., 0.] {
            point[0] = -0.15;
        }
    }
    let degree = |m: &PolyMesh, v| m.edges.values().filter(|e| e.vertices.contains(&v)).count();
    let mut accepted = 0;
    for &edge in mesh.edges.keys() {
        for rotation in 1..=2 {
            let Ok(plan) = character_topology::relocate_quad_poles(&mesh, edge, rotation, 0.01)
            else {
                continue;
            };
            accepted += 1;
            eprintln!(
                "relocation fixture edge {:?} endpoints {:?} rotation {}",
                edge, mesh.edges[&edge].vertices, rotation
            );
            assert_eq!(plan.topology.vertices, mesh.vertices);
            assert_eq!(plan.topology.faces.len(), mesh.faces.len());
            assert_eq!(plan.topology.edges.len(), mesh.edges.len());
            for &v in &plan.vertex_roles["previous_poles"] {
                assert_eq!(degree(&plan.topology, v), 4);
            }
            assert_eq!(degree(&plan.topology, plan.vertex_roles["pole_3"][0]), 3);
            assert_eq!(degree(&plan.topology, plan.vertex_roles["pole_5"][0]), 5);
            for (&id, old_edge) in &mesh.edges {
                if id != edge {
                    assert_eq!(plan.topology.edges[&id], *old_edge);
                }
            }
            let changed: BTreeSet<_> = mesh
                .vertices
                .keys()
                .copied()
                .filter(|&v| degree(&mesh, v) != degree(&plan.topology, v))
                .collect();
            let expected: BTreeSet<_> = plan.vertex_roles["previous_poles"]
                .iter()
                .chain(&plan.vertex_roles["pole_3"])
                .chain(&plan.vertex_roles["pole_5"])
                .copied()
                .collect();
            assert_eq!(changed, expected);
            for &id in &plan.output_roles["patch"] {
                let f = &plan.topology.faces[&id];
                assert_eq!(f.material, 7);
                assert_eq!(f.shading, FaceShading::Smooth);
                for (i, v) in f.vertices.iter().enumerate() {
                    let (&owner, old) = mesh
                        .faces
                        .iter()
                        .find(|(_, f)| f.vertices.contains(v))
                        .unwrap();
                    let j = old.vertices.iter().position(|x| x == v).unwrap();
                    assert_eq!(f.corner_uvs[i], old.corner_uvs[j]);
                    assert_eq!(
                        plan.topology.game_attributes.uv1[&id][i],
                        mesh.game_attributes.uv1[&owner][j]
                    );
                    assert_eq!(
                        plan.topology.game_attributes.colors[&id][i],
                        mesh.game_attributes.colors[&owner][j]
                    );
                }
            }
            for (&id, f) in &mesh.faces {
                if !plan.output_roles["patch"].contains(&id) {
                    assert_eq!(plan.topology.faces[&id], *f);
                }
            }
            let mut protected = mesh.clone();
            protected.edges.get_mut(&edge).unwrap().seam = true;
            assert!(
                character_topology::relocate_quad_poles(&protected, edge, rotation, 0.01).is_err()
            );
            assert!(
                character_topology::relocate_quad_poles(&mesh, edge, rotation, f32::NAN).is_err()
            );
        }
    }
    assert!(
        accepted > 0,
        "supported quartet must contain a relocatable pair"
    );
    assert!(
        mesh.edges
            .keys()
            .all(|&e| character_topology::relocate_quad_poles(&source, e, 1, 0.01).is_err())
    );
}

#[test]
fn pole_relocation_enforces_represented_surface_bound() {
    let mut mesh = obj::import_obj(
        include_str!("../../../docs/examples/pole-relocate-source.obj"),
        &obj::ImportOptions::default(),
        1,
    )
    .unwrap()
    .mesh;
    let (edge, rotation) = mesh
        .edges
        .keys()
        .find_map(|&edge| {
            (1..=2).find_map(|rotation| {
                character_topology::relocate_quad_poles(&mesh, edge, rotation, 0.01)
                    .is_ok()
                    .then_some((edge, rotation))
            })
        })
        .unwrap();
    let v = mesh.edges[&edge].vertices[0];
    mesh.vertices.get_mut(&v).unwrap()[2] = 0.05;
    for face in mesh.faces.values_mut() {
        face.quad_diagonal = Some(QuadDiagonal::ZeroTwo);
    }
    assert!(character_topology::relocate_quad_poles(&mesh, edge, rotation, 1.).is_ok());
    assert!(character_topology::relocate_quad_poles(&mesh, edge, rotation, 0.000001).is_err());
}
