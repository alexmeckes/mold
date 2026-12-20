use mesh_model::{
    edge_path_sweep::{Ordering, Params},
    *,
};
use std::collections::{BTreeMap, BTreeSet};
fn source() -> PolyMesh {
    let mut mesh = obj::import_obj(
        "v -1 -1 0\nv 1 -1 -0\nv 1 1 0\nv -1 1 0\nf 1 2 3 4\n",
        &obj::ImportOptions::default(),
        1,
    )
    .unwrap()
    .mesh;
    for (&id, face) in &mut mesh.faces {
        face.material = 7;
        face.shading = FaceShading::Smooth;
        mesh.game_attributes.uv1.insert(id, face.corner_uvs.clone());
        mesh.game_attributes
            .colors
            .insert(id, vec![[0.25, 0.5, 0.75, 1.]; 4]);
    }
    for edge in mesh.edges.values_mut() {
        edge.seam = true;
        edge.crease = 0.5;
    }
    mesh
}
fn params(ordering: Ordering) -> Params {
    Params {
        ordering,
        section: vec![
            [-0.0625, 0.0625],
            [0.0625, 0.0625],
            [0.0625, 0.1875],
            [-0.0625, 0.1875],
        ],
        initial_up: [0., 0., 1.],
        twist_degrees: 0.,
        material: 9,
    }
}
fn vertex(mesh: &PolyMesh, p: [f32; 3]) -> VertexId {
    *mesh.vertices.iter().find(|(_, q)| **q == p).unwrap().0
}
fn edge(mesh: &PolyMesh, a: VertexId, b: VertexId) -> EdgeId {
    *mesh
        .edges
        .iter()
        .find(|(_, e)| e.vertices.contains(&a) && e.vertices.contains(&b))
        .unwrap()
        .0
}
fn operation(edges: Vec<EdgeId>, params: Params) -> Operation {
    Operation::EdgePathSweep {
        edges,
        params: Box::new(params),
    }
}
fn unchanged(before: &PolyMesh, after: &PolyMesh) {
    for (id, p) in &before.vertices {
        assert_eq!(after.vertices[id].map(f32::to_bits), p.map(f32::to_bits));
    }
    for (id, f) in &before.faces {
        assert_eq!(&after.faces[id], f);
    }
    for (id, e) in &before.edges {
        assert_eq!(&after.edges[id], e);
    }
    for (id, uv) in &before.game_attributes.uv1 {
        assert_eq!(&after.game_attributes.uv1[id], uv);
    }
    for (id, c) in &before.game_attributes.colors {
        assert_eq!(&after.game_attributes.colors[id], c);
    }
}
#[test]
fn edge_path_open_source_offset_orientation_roles_and_reversed_traversal() {
    let source = source();
    let a = vertex(&source, [-1., -1., 0.]);
    let b = vertex(&source, [1., -1., 0.]);
    let selected = edge(&source, a, b);
    for (start, end, sign) in [(a, b, 1.), (b, a, -1.)] {
        let plan = plan(
            &source,
            &operation(vec![selected], params(Ordering::Open { start })),
        )
        .unwrap();
        let mesh = evaluate_reference(&plan).unwrap();
        unchanged(&source, &mesh);
        validate(&mesh).unwrap();
        assert_eq!(plan.vertex_roles["guide"], vec![start, end]);
        assert_eq!(plan.edge_roles["guide"], vec![selected]);
        assert_eq!(plan.output_roles["outer_walls"].len(), 8);
        assert_eq!(plan.output_roles["interval_0"].len(), 8);
        assert_eq!(plan.output_roles["start_cap"].len(), 1);
        assert_eq!(plan.output_roles["end_cap"].len(), 1);
        for i in 0..2 {
            let center = source.vertices[&[start, end][i]];
            for (id, section) in plan.vertex_roles[&format!("ring_{i}")]
                .iter()
                .zip(params(Ordering::Open { start }).section)
            {
                // up=+Z, tangent=+/-X gives local X=+/-Y.
                let expected = [
                    center[0],
                    center[1] + sign * section[0] as f32,
                    section[1] as f32,
                ];
                assert_eq!(mesh.vertices[id], expected);
            }
            assert_eq!(plan.edge_roles[&format!("ring_{i}")].len(), 4);
        }
        for id in &plan.output_roles["faces"] {
            assert_eq!(mesh.faces[id].material, 9);
            assert!(!mesh.game_attributes.uv1.contains_key(id));
            assert!(!mesh.game_attributes.colors.contains_key(id));
            assert_eq!(plan.provenance[id].len(), 1);
        }
    }
}
#[test]
fn edge_path_closed_cycle_has_exact_station_count_and_shared_seam() {
    let source = source();
    let seam = vertex(&source, [-1., -1., 0.]);
    for next in [
        vertex(&source, [1., -1., 0.]),
        vertex(&source, [-1., 1., 0.]),
    ] {
        let plan = plan(
            &source,
            &operation(
                source.edges.keys().rev().copied().collect(),
                params(Ordering::Closed { seam, next }),
            ),
        )
        .unwrap();
        let mesh = evaluate_reference(&plan).unwrap();
        unchanged(&source, &mesh);
        validate(&mesh).unwrap();
        assert_eq!(plan.vertex_roles["guide"].len(), 4);
        assert_eq!(plan.vertex_roles["guide"][0], seam);
        assert_eq!(plan.vertex_roles["guide"][1], next);
        assert_eq!(mesh.vertices.len() - source.vertices.len(), 16);
        assert_eq!(plan.output_roles["faces"].len(), 32);
        assert!(!plan.output_roles.contains_key("start_cap"));
        assert!(!plan.output_roles.contains_key("end_cap"));
        let generated = plan.output_roles["faces"]
            .iter()
            .copied()
            .collect::<BTreeSet<_>>();
        let mut incidence = BTreeMap::<[VertexId; 2], usize>::new();
        for id in &generated {
            let face = &mesh.faces[id];
            for i in 0..face.vertices.len() {
                let mut pair = [
                    face.vertices[i],
                    face.vertices[(i + 1) % face.vertices.len()],
                ];
                pair.sort();
                *incidence.entry(pair).or_default() += 1;
            }
        }
        assert!(incidence.values().all(|count| *count == 2));
        for i in 0..4 {
            assert_eq!(plan.vertex_roles[&format!("ring_{i}")].len(), 4);
            assert_eq!(plan.output_roles[&format!("interval_{i}")].len(), 8);
        }
    }
}
#[test]
fn edge_path_rejects_bad_guide_normal_section_and_contact_atomically() {
    let source = source();
    let before = source.clone();
    let a = vertex(&source, [-1., -1., 0.]);
    let b = vertex(&source, [1., -1., 0.]);
    let c = vertex(&source, [1., 1., 0.]);
    let d = vertex(&source, [-1., 1., 0.]);
    let ab = edge(&source, a, b);
    let mut cases = vec![
        operation(vec![ab, ab], params(Ordering::Open { start: a })),
        operation(vec![ab], params(Ordering::Open { start: c })),
        operation(
            vec![ab, edge(&source, c, d)],
            params(Ordering::Open { start: a }),
        ),
        operation(
            source.edges.keys().copied().collect(),
            params(Ordering::Closed { seam: a, next: c }),
        ),
    ];
    let mut up = params(Ordering::Open { start: a });
    up.initial_up = [1., 0., 0.];
    cases.push(operation(vec![ab], up));
    let mut crossing = params(Ordering::Open { start: a });
    crossing.section = vec![[-0.1, 0.1], [0.1, 0.3], [-0.1, 0.3], [0.1, 0.1]];
    cases.push(operation(vec![ab], crossing));
    let mut contact = params(Ordering::Open { start: a });
    contact.section = vec![[-0.1, -0.1], [0.1, -0.1], [0.1, 0.1], [-0.1, 0.1]];
    cases.push(operation(vec![ab], contact));
    let mut twist = params(Ordering::Closed { seam: a, next: b });
    twist.twist_degrees = 0.0000000000000001;
    cases.push(operation(source.edges.keys().copied().collect(), twist));
    let mut huge = params(Ordering::Open { start: a });
    huge.section = vec![[1e50, 0.1], [1e50, 0.2], [1e50 + 1e35, 0.2]];
    cases.push(operation(vec![ab], huge));
    for operation in cases {
        assert!(plan(&source, &operation).is_err());
        assert_eq!(source, before);
    }
    let source2 = obj::import_obj(
        "v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nf 1 2 3\nf 1 3 4\n",
        &obj::ImportOptions::default(),
        1,
    )
    .unwrap()
    .mesh;
    let a = vertex(&source2, [0., 0., 0.]);
    let c = vertex(&source2, [1., 1., 0.]);
    assert!(
        plan(
            &source2,
            &operation(
                vec![edge(&source2, a, c)],
                params(Ordering::Open { start: a })
            )
        )
        .is_err()
    );
}

#[test]
fn edge_path_keeps_all_64_stations_and_rejects_oversized_open_guides() {
    let mut obj = String::new();
    for y in [0, 1] {
        for x in 0..=64 {
            obj.push_str(&format!("v {x} {y} 0\n"));
        }
    }
    for x in 0..64 {
        obj.push_str(&format!(
            "f {} {} {} {}\n",
            x + 1,
            x + 2,
            65 + x + 2,
            65 + x + 1
        ));
    }
    let source = obj::import_obj(&obj, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh;
    let start = vertex(&source, [0., 0., 0.]);
    let selected = (0..64)
        .map(|x| {
            edge(
                &source,
                vertex(&source, [x as f32, 0., 0.]),
                vertex(&source, [(x + 1) as f32, 0., 0.]),
            )
        })
        .collect::<Vec<_>>();
    assert!(
        plan(
            &source,
            &operation(selected.clone(), params(Ordering::Open { start }))
        )
        .is_err()
    );
    let planned = plan(
        &source,
        &operation(selected[..63].to_vec(), params(Ordering::Open { start })),
    )
    .unwrap();
    assert_eq!(planned.vertex_roles["guide"].len(), 64);
    assert_eq!(planned.vertex_roles["ring_63"].len(), 4);
    assert_eq!(planned.vertex_roles["created"].len(), 64 * 4);
    assert_eq!(planned.output_roles["outer_walls"].len(), 63 * 8);
    let mesh = evaluate_reference(&planned).unwrap();
    unchanged(&source, &mesh);
    assert_eq!(mesh.vertices[&planned.vertex_roles["ring_63"][0]][0], 63.);
    let mut exhausted = source.clone();
    exhausted.next_id = u64::MAX;
    assert!(
        plan(
            &exhausted,
            &operation(selected[..63].to_vec(), params(Ordering::Open { start }))
        )
        .is_err()
    );
    assert_eq!(exhausted.next_id, u64::MAX);
}

#[test]
fn edge_path_section_winding_uses_numeric_signed_zero_extreme() {
    let source = source();
    let start = vertex(&source, [-1., -1., 0.]);
    let end = vertex(&source, [1., -1., 0.]);
    let mut controls = params(Ordering::Open { start });
    controls.section = vec![
        [0., 0.0625],
        [0.0625, 0.0625],
        [0.0625, 0.1875],
        [0., 0.1875],
        [-0., 0.125],
    ];
    let before = controls.section.clone();
    let planned = plan(
        &source,
        &operation(vec![edge(&source, start, end)], controls.clone()),
    )
    .unwrap();
    let mesh = evaluate_reference(&planned).unwrap();
    assert_eq!(planned.vertex_roles["ring_0"].len(), 5);
    assert_eq!(controls.section[4][0].to_bits(), (-0.0f64).to_bits());
    for (actual, expected) in controls
        .section
        .iter()
        .flatten()
        .zip(before.iter().flatten())
    {
        assert_eq!(actual.to_bits(), expected.to_bits());
    }
    for (id, section) in planned.vertex_roles["ring_0"].iter().zip(&before) {
        assert_eq!(
            mesh.vertices[id],
            [
                source.vertices[&start][0],
                source.vertices[&start][1] + section[0] as f32,
                section[1] as f32
            ]
        );
    }
    unchanged(&source, &mesh);
}

#[test]
fn edge_path_owned_remaps_keep_asymmetric_section_indices_for_both_adapters() {
    let source = source();
    let seam = vertex(&source, [-1., -1., 0.]);
    let other = vertex(&source, [1., -1., 0.]);
    let adjacent = vertex(&source, [-1., 1., 0.]);
    let section = vec![
        [0.03125, 0.0625],
        [0.125, 0.078125],
        [0.0625, 0.203125],
        [-0.09375, 0.1875],
        [-0.0625, 0.09375],
    ];
    for closed in [false, true] {
        for reverse in [false, true] {
            for up_sign in [-1., 1.] {
                for clockwise in [false, true] {
                    let ordering = if closed {
                        Ordering::Closed {
                            seam,
                            next: if reverse { adjacent } else { other },
                        }
                    } else {
                        Ordering::Open {
                            start: if reverse { other } else { seam },
                        }
                    };
                    let mut controls = params(ordering);
                    controls.section = section.clone();
                    if clockwise {
                        controls.section.reverse();
                    }
                    controls.initial_up = [0., 0., up_sign];
                    let selected = if closed {
                        source.edges.keys().rev().copied().collect()
                    } else {
                        vec![edge(&source, seam, other)]
                    };
                    let planned = plan(&source, &operation(selected, controls)).unwrap();
                    let mesh = evaluate_reference(&planned).unwrap();
                    let guide = &planned.vertex_roles["guide"];
                    let created = guide
                        .iter()
                        .enumerate()
                        .flat_map(|(i, _)| {
                            planned.vertex_roles[&format!("ring_{i}")].iter().copied()
                        })
                        .collect::<Vec<_>>();
                    assert_eq!(planned.vertex_roles["created"], created);
                    for (i, center_id) in guide.iter().enumerate() {
                        let center = source.vertices[center_id].map(f64::from);
                        let difference = |a: VertexId, b: VertexId| {
                            let a = source.vertices[&a];
                            let b = source.vertices[&b];
                            let d = [
                                f64::from(b[0]) - f64::from(a[0]),
                                f64::from(b[1]) - f64::from(a[1]),
                            ];
                            let l = d[0].hypot(d[1]);
                            [d[0] / l, d[1] / l]
                        };
                        let tangent = if !closed && i == 0 {
                            difference(guide[0], guide[1])
                        } else if !closed && i + 1 == guide.len() {
                            difference(guide[i - 1], guide[i])
                        } else {
                            let a =
                                difference(guide[(i + guide.len() - 1) % guide.len()], guide[i]);
                            let b = difference(guide[i], guide[(i + 1) % guide.len()]);
                            let d = [a[0] + b[0], a[1] + b[1]];
                            let l = d[0].hypot(d[1]);
                            [d[0] / l, d[1] / l]
                        };
                        let ring = &planned.vertex_roles[&format!("ring_{i}")];
                        for (id, section) in ring.iter().zip(&section) {
                            // Independent planar frame: Y is explicit +/-Z; X=Y cross T.
                            let expected = [
                                center[0] - up_sign * tangent[1] * section[0],
                                center[1] + up_sign * tangent[0] * section[0],
                                center[2] + up_sign * section[1],
                            ];
                            for (k, &expected_k) in expected.iter().enumerate() {
                                assert!(
                                    (f64::from(mesh.vertices[id][k]) - expected_k).abs() < 5e-7
                                );
                            }
                        }
                    }
                    for j in 0..section.len() {
                        let mut expected = BTreeSet::new();
                        let intervals = if closed { guide.len() } else { guide.len() - 1 };
                        for i in 0..intervals {
                            for r in [i, (i + 1) % guide.len()] {
                                let ring = &planned.vertex_roles[&format!("ring_{r}")];
                                expected.insert(ring[j]);
                                expected.insert(ring[(j + 1) % section.len()]);
                            }
                        }
                        let actual = planned.output_roles[&format!("surfaces.edge_{j}")]
                            .iter()
                            .flat_map(|id| mesh.faces[id].vertices.iter().copied())
                            .collect::<BTreeSet<_>>();
                        assert_eq!(actual, expected);
                    }
                    unchanged(&source, &mesh);
                }
            }
        }
    }
}
