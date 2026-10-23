use mesh_model::*;

fn square(n: usize, r: f32) -> Vec<[f32; 3]> {
    (0..n)
        .map(|i| {
            let t = (i % (n / 4)) as f32 / (n / 4) as f32;
            match i / (n / 4) {
                0 => [-r + 2. * r * t, -r, 0.],
                1 => [r, -r + 2. * r * t, 0.],
                2 => [r - 2. * r * t, r, 0.],
                _ => [-r, r - 2. * r * t, 0.],
            }
        })
        .collect()
}
fn import(points: Vec<[f32; 3]>, faces: Vec<Vec<usize>>) -> PolyMesh {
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
fn collar(n: usize) -> PolyMesh {
    let points = square(n, 2.).into_iter().chain(square(n, 1.)).collect();
    let faces = (0..n)
        .map(|i| vec![i, (i + 1) % n, (i + 1) % n + n, i + n])
        .collect();
    import(points, faces)
}
fn radius(p: [f32; 3]) -> f32 {
    p[0].abs().max(p[1].abs())
}
fn ring(mesh: &PolyMesh, r: f32) -> Vec<EdgeId> {
    mesh.edges
        .iter()
        .filter_map(|(&id, e)| {
            e.vertices
                .iter()
                .all(|v| radius(mesh.vertices[v]) == r)
                .then_some(id)
        })
        .collect()
}
fn pins(mesh: &PolyMesh, r: f32) -> Vec<VertexId> {
    mesh.vertices
        .iter()
        .filter_map(|(&id, p)| (p[0].abs() == r && p[1].abs() == r).then_some(id))
        .collect()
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
fn incidence(mesh: &PolyMesh, e: &PolyEdge) -> usize {
    mesh.faces
        .values()
        .filter(|f| {
            f.boundary_corner_pairs().unwrap().iter().any(|&(i, j)| {
                let mut p = [f.vertices[i], f.vertices[j]];
                p.sort();
                p == e.vertices
            })
        })
        .count()
}
fn assert_quads(mesh: &PolyMesh, faces: &[FaceId]) {
    for id in faces {
        let f = &mesh.faces[id];
        assert_eq!(f.vertices.len(), 4);
        assert!(f.quad_diagonal.is_some());
        for i in 0..4 {
            let a = mesh.vertices[&f.vertices[(i + 3) % 4]];
            let p = mesh.vertices[&f.vertices[i]];
            let b = mesh.vertices[&f.vertices[(i + 1) % 4]];
            let cross = (f64::from(a[0]) - f64::from(p[0])) * (f64::from(b[1]) - f64::from(p[1]))
                - (f64::from(a[1]) - f64::from(p[1])) * (f64::from(b[0]) - f64::from(p[0]));
            assert!(cross.abs() > 1e-8, "straight quad corner in {id:?}");
        }
        assert_eq!(f.material, 7);
        assert_eq!(f.shading, FaceShading::Smooth);
        assert_eq!(mesh.game_attributes.uv1[id], f.corner_uvs);
        for (i, v) in f.vertices.iter().enumerate() {
            let p = mesh.vertices[v];
            let c = mesh.game_attributes.colors[id][i];
            assert!((c[0] - (p[0] + 4.) / 8.).abs() < 1e-6);
            assert!((c[1] - (p[1] + 4.) / 8.).abs() < 1e-6);
        }
    }
}
fn resample(mesh: &PolyMesh, count: u32) -> Operation {
    let pins = pins(mesh, 2.);
    Operation::QuadResampleBoundary {
        edges: ring(mesh, 2.),
        seed: pins[0],
        pins,
        count,
    }
}
#[test]
fn collar_add_remove_are_true_quads_with_exact_planar_annulus_area_and_fixed_pins() {
    for (n, count) in [(8, 16), (16, 8), (8, 8)] {
        let mut mesh = collar(n);
        attributed(&mut mesh);
        let before = mesh.clone();
        let p = plan(&mesh, &resample(&mesh, count)).unwrap();
        let out = evaluate_reference(&p).unwrap();
        validate(&out).unwrap();
        assert_eq!(mesh, before);
        assert_eq!(p.vertex_roles["loop"].len(), count as usize);
        assert_eq!(p.edge_roles["loop"].len(), count as usize);
        assert_eq!(p.vertex_roles["opposite"].len(), n);
        assert_eq!(p.edge_roles["opposite"].len(), n);
        assert_eq!(
            p.output_roles["resampled_faces"].len(),
            if n == count as usize { n } else { 28 }
        );
        assert!((area(&out, &p.output_roles["faces"]) - 12.).abs() < 1e-10);
        for id in p.vertex_roles["pins"]
            .iter()
            .chain(&p.vertex_roles["opposite"])
        {
            assert_eq!(out.vertices[id], mesh.vertices[id]);
        }
        assert!(mesh.faces.keys().all(|id| !out.faces.contains_key(id)));
        assert!(
            out.edges
                .values()
                .all(|e| [1, 2].contains(&incidence(&out, e)))
        );
        assert_quads(&out, &p.output_roles["faces"]);
        for id in &p.output_roles["faces"] {
            assert_eq!(p.provenance[id].len(), n);
        }
        for id in &p.edge_roles["loop"] {
            assert_eq!(out.edges[id].crease, 0.375);
        }
        let continuation = plan(
            &out,
            &Operation::ExtrudeEdges {
                edges: p.edge_roles["loop"].clone(),
                offset: [0., 0., 1.],
                segments: 1,
            },
        )
        .unwrap();
        validate(&evaluate_reference(&continuation).unwrap()).unwrap();
        if n != count as usize {
            let again = plan(
                &out,
                &Operation::QuadResampleBoundary {
                    edges: p.edge_roles["loop"].clone(),
                    seed: p.vertex_roles["pins"][0],
                    pins: p.vertex_roles["pins"].clone(),
                    count: n as u32,
                },
            );
            if count as usize > n {
                // The fine mouth still has a regular immediate collar. Its
                // fixed opposite is the generated transition ring.
                let again = again.unwrap();
                assert_eq!(
                    again.vertex_roles["opposite"]
                        .iter()
                        .copied()
                        .collect::<std::collections::BTreeSet<_>>(),
                    p.vertex_roles["transition"].iter().copied().collect()
                );
                validate(&evaluate_reference(&again).unwrap()).unwrap();
            } else {
                assert!(again.is_err());
            }
        }
    }
}
fn bridge_fixture() -> PolyMesh {
    let points = square(8, 1.)
        .into_iter()
        .chain(square(16, 2.))
        .chain(square(16, 3.))
        .collect();
    let mut faces = vec![(0..8).collect()];
    faces.extend((0..16).map(|i| vec![8 + i, 24 + i, 24 + (i + 1) % 16, 8 + (i + 1) % 16]));
    import(points, faces)
}
fn bridge(mesh: &PolyMesh, reverse: bool) -> Operation {
    let (a, b) = if reverse { (2., 1.) } else { (1., 2.) };
    Operation::QuadTransitionBridge {
        first: ring(mesh, a),
        second: ring(mesh, b),
        first_anchor: [-a, -a, 0.],
        second_anchor: [-b, -b, 0.],
        anchor_tolerance: 0.001,
    }
}
#[test]
fn bridge_retains_both_boundaries_and_source_fields_for_both_argument_orders() {
    for reverse in [false, true] {
        let mut mesh = bridge_fixture();
        attributed(&mut mesh);
        let before = mesh.clone();
        let p = plan(&mesh, &bridge(&mesh, reverse)).unwrap();
        let out = evaluate_reference(&p).unwrap();
        validate(&out).unwrap();
        assert_eq!(mesh, before);
        assert_eq!(p.output_roles["bridge"].len(), 28);
        assert_eq!(p.vertex_roles["inserted"].len(), 16);
        assert!((area(&out, &p.output_roles["bridge"]) - 12.).abs() < 1e-10);
        assert!((area(&out, &out.faces.keys().copied().collect::<Vec<_>>()) - 36.).abs() < 1e-10);
        for (id, position) in &mesh.vertices {
            assert_eq!(out.vertices[id], *position);
        }
        for (id, face) in &mesh.faces {
            assert_eq!(out.faces[id], *face);
            assert_eq!(
                out.game_attributes.colors[id],
                mesh.game_attributes.colors[id]
            );
            assert_eq!(out.game_attributes.uv1[id], mesh.game_attributes.uv1[id]);
        }
        for id in p.edge_roles["first"].iter().chain(&p.edge_roles["second"]) {
            assert_eq!(out.edges[id], mesh.edges[id]);
            assert_eq!(incidence(&out, &out.edges[id]), 2);
        }
        assert_quads(&out, &p.output_roles["bridge"]);
        assert_eq!(p.vertex_roles["coarse_poles"].len(), 4);
        assert_eq!(p.vertex_roles["fine_poles"].len(), 4);
        for v in &p.vertex_roles["fine_poles"] {
            assert!(p.vertex_roles["transition"].contains(v));
            assert_eq!(
                out.edges
                    .values()
                    .filter(|e| e.vertices.contains(v))
                    .count(),
                3
            );
        }

        assert!(
            out.edges
                .values()
                .all(|e| [1, 2].contains(&incidence(&out, e)))
        );
    }
}
#[test]
fn transition_rejects_bad_ratio_metadata_attachments_and_numeric_placement_without_mutation() {
    let mesh = collar(8);
    let before = mesh.clone();
    for count in [0, 3, 6, 10, 65] {
        assert!(plan(&mesh, &resample(&mesh, count)).is_err());
    }
    let mut op = resample(&mesh, 16);
    if let Operation::QuadResampleBoundary { pins, .. } = &mut op {
        pins.push(pins[0]);
    }
    assert!(plan(&mesh, &op).is_err());
    assert_eq!(mesh, before);
    for mutation in 0..4 {
        let mut mesh = bridge_fixture();
        attributed(&mut mesh);
        let id = *mesh.faces.keys().next().unwrap();
        match mutation {
            0 => {
                mesh.faces.get_mut(&id).unwrap().material = 9;
            }
            1 => {
                mesh.game_attributes.uv1.remove(&id);
            }
            2 => {
                let second = *mesh.faces.keys().nth(1).unwrap();
                mesh.game_attributes.colors.get_mut(&second).unwrap()[0][0] = 0.1;
            }
            _ => {
                for p in mesh.vertices.values_mut() {
                    p[0] += 1e7;
                    p[1] += 1e7;
                }
            }
        }
        let before = mesh.clone();
        let op = if mutation == 3 {
            let mut op = bridge(&bridge_fixture(), false);
            if let Operation::QuadTransitionBridge {
                first_anchor,
                second_anchor,
                ..
            } = &mut op
            {
                first_anchor[0] += 1e7;
                first_anchor[1] += 1e7;
                second_anchor[0] += 1e7;
                second_anchor[1] += 1e7;
            }
            op
        } else {
            bridge(&mesh, false)
        };
        assert!(plan(&mesh, &op).is_err(), "mutation {mutation}");
        assert_eq!(mesh, before);
    }
    let mesh = bridge_fixture();
    let mut op = bridge(&mesh, false);
    if let Operation::QuadTransitionBridge {
        first_anchor,
        anchor_tolerance,
        ..
    } = &mut op
    {
        *first_anchor = [-0.5, -1., 0.];
        *anchor_tolerance = 2.;
    }
    assert!(plan(&mesh, &op).is_err());
}

#[test]
fn reconstructed_quad_collar_can_be_shelled_with_known_volume() {
    for (n, count) in [(8, 16), (16, 8)] {
        let mesh = collar(n);
        let out = evaluate_reference(&plan(&mesh, &resample(&mesh, count)).unwrap()).unwrap();
        let shell = plan(
            &out,
            &Operation::QuadShell {
                faces: out.faces.keys().copied().collect(),
                params: quad_shell::QuadShellParams {
                    thickness: 0.125,
                    placement: variable_shell::ShellPlacement::Outward,
                    weights: vec![],
                },
            },
        )
        .unwrap();
        let closed = evaluate_reference(&shell).unwrap();
        validate(&closed).unwrap();
        assert!(closed.faces.values().all(|f| f.vertices.len() == 4));
        assert!(closed.edges.values().all(|e| incidence(&closed, e) == 2));
        let t = triangulate(&closed).unwrap();
        let volume = t
            .mesh
            .triangles
            .iter()
            .map(|tri| {
                let [a, b, c] = tri.map(|i| t.mesh.positions[i as usize].map(f64::from));
                (a[0] * (b[1] * c[2] - b[2] * c[1])
                    + a[1] * (b[2] * c[0] - b[0] * c[2])
                    + a[2] * (b[0] * c[1] - b[1] * c[0]))
                    / 6.
            })
            .sum::<f64>();
        assert!((volume - 1.5).abs() < 1e-9);
    }
}

#[test]
fn source_budget_precedes_spatial_validation() {
    let mut mesh = collar(8);
    let op = resample(&mesh, 16);
    for i in 0..16385 {
        mesh.vertices.insert(VertexId(100000 + i), [f32::NAN; 3]);
    }
    let error = plan(&mesh, &op).unwrap_err().to_string();
    assert!(error.contains("source exceeds"), "{error}");
}

#[test]
fn fixed_opposite_ring_keeps_existing_attached_source_faces_and_edge_policies() {
    let n = 8;
    let points = square(n, 2.)
        .into_iter()
        .chain(square(n, 1.))
        .chain(square(n, 0.5))
        .collect();
    let faces = (0..2)
        .flat_map(|ring| {
            (0..n).map(move |i| {
                vec![
                    ring * n + i,
                    ring * n + (i + 1) % n,
                    (ring + 1) * n + (i + 1) % n,
                    (ring + 1) * n + i,
                ]
            })
        })
        .collect();
    let mut mesh = import(points, faces);
    attributed(&mut mesh);
    let untouched = mesh
        .faces
        .iter()
        .filter_map(|(&id, f)| {
            f.vertices
                .iter()
                .all(|v| radius(mesh.vertices[v]) <= 1.)
                .then_some(id)
        })
        .collect::<Vec<_>>();
    let p = plan(&mesh, &resample(&mesh, 16)).unwrap();
    let out = evaluate_reference(&p).unwrap();
    for id in untouched {
        assert_eq!(out.faces[&id], mesh.faces[&id]);
        assert_eq!(
            out.game_attributes.colors[&id],
            mesh.game_attributes.colors[&id]
        );
        assert_eq!(out.game_attributes.uv1[&id], mesh.game_attributes.uv1[&id]);
    }
    for id in &p.edge_roles["opposite"] {
        assert_eq!(out.edges[id], mesh.edges[id]);
        assert_eq!(incidence(&out, &out.edges[id]), 2);
    }
}

#[test]
fn conflicting_merged_mouth_policies_and_nonboundary_selections_reject_atomically() {
    let mut mesh = collar(16);
    let edges = ring(&mesh, 2.);
    mesh.edges.get_mut(&edges[0]).unwrap().crease = 0.75;
    let before = mesh.clone();
    assert!(plan(&mesh, &resample(&mesh, 8)).is_err());
    assert_eq!(mesh, before);
    let mesh = collar(8);
    let mut edges = ring(&mesh, 2.);
    edges[0] = *mesh
        .edges
        .iter()
        .find(|(_, e)| {
            radius(mesh.vertices[&e.vertices[0]]) != radius(mesh.vertices[&e.vertices[1]])
        })
        .unwrap()
        .0;
    let pins = pins(&mesh, 2.);
    let before = mesh.clone();
    assert!(
        plan(
            &mesh,
            &Operation::QuadResampleBoundary {
                edges,
                seed: pins[0],
                pins,
                count: 16
            }
        )
        .is_err()
    );
    assert_eq!(mesh, before);
}
