use mesh_model::*;
use std::collections::{BTreeMap, BTreeSet};
fn source(quads: bool) -> PolyMesh {
    serde_json::from_str(if quads {
        include_str!("fixtures/perforated-inset-two-ports-quads.mesh.json")
    } else {
        include_str!("fixtures/perforated-inset-two-ports.mesh.json")
    })
    .unwrap()
}
fn selected(m: &PolyMesh) -> Vec<FaceId> {
    m.faces
        .iter()
        .filter_map(|(&id, f)| {
            f.vertices
                .iter()
                .all(|v| m.vertices[v][2] != -2.)
                .then_some(id)
        })
        .collect()
}
fn key(mut pair: [VertexId; 2]) -> [VertexId; 2] {
    pair.sort();
    pair
}
fn holes(m: &PolyMesh, faces: &[FaceId]) -> Vec<perforated_region_extrude::NamedHole> {
    let mut incidence = BTreeMap::new();
    for id in faces {
        let q = &m.faces[id].vertices;
        for i in 0..q.len() {
            *incidence
                .entry(key([q[i], q[(i + 1) % q.len()]]))
                .or_insert(0) += 1;
        }
    }
    [("sensor", -1.), ("coolant", 1.)]
        .into_iter()
        .map(|(name, x)| {
            let edges = m
                .edges
                .iter()
                .filter_map(|(&id, e)| {
                    (incidence.get(&key(e.vertices)) == Some(&1)
                        && e.vertices.iter().all(|v| {
                            let p = m.vertices[v];
                            (p[0] - x).abs() <= 0.5 && p[1].abs() <= 0.5
                        }))
                    .then_some(id)
                })
                .collect::<Vec<_>>();
            assert_eq!(edges.len(), 4);
            perforated_region_extrude::NamedHole {
                name: name.into(),
                edges,
            }
        })
        .collect()
}
fn operation(
    m: &PolyMesh,
    faces: Vec<FaceId>,
    rings: Vec<inset_surface_region::Ring>,
) -> Operation {
    let holes = holes(m, &faces);
    Operation::InsetPerforatedSurfaceRegion {
        faces,
        holes,
        params: Box::new(perforated_surface_inset::Params {
            direction: [0., 0., 1.],
            rings,
        }),
    }
}
fn ring(width: f32, depth: f32) -> inset_surface_region::Ring {
    inset_surface_region::Ring { width, depth }
}
fn count(m: &PolyMesh, ids: &[FaceId]) -> usize {
    ids.iter()
        .map(|id| m.faces[id].vertices.len() + 2 * m.faces[id].hole_starts.len() - 2)
        .sum()
}
fn check(m: &PolyMesh, p: &OperationPlan, source: &PolyMesh, faces: &[FaceId], levels: usize) {
    let cap = faces.len();
    assert_eq!(p.output_roles["cap"].len(), cap);
    assert_eq!(p.output_roles["band"].len(), 24 * levels);
    assert_eq!(p.output_roles["outer_bands"].len(), 16 * levels);
    assert_eq!(p.output_roles["hole_bands.sensor"].len(), 4 * levels);
    assert_eq!(p.output_roles["hole_bands.coolant"].len(), 4 * levels);
    let n = source.vertices.len() + 24 * levels;
    let f = source.faces.len() + 24 * levels;
    assert_eq!(
        (m.vertices.len(), m.faces.len(), m.edges.len()),
        (n, f, n + f + 2)
    );
    assert_eq!(
        count(m, &m.faces.keys().copied().collect::<Vec<_>>()),
        100 + 48 * levels
    );
    for (&v, p) in &source.vertices {
        assert_eq!(p.map(f32::to_bits), m.vertices[&v].map(f32::to_bits));
    }
    for (&id, f) in &source.faces {
        if !faces.contains(&id) {
            assert_eq!(
                serde_json::to_vec(f).unwrap(),
                serde_json::to_vec(&m.faces[&id]).unwrap()
            );
        }
    }
    for i in 0..=levels {
        assert_eq!(p.vertex_roles[&format!("loop_{i}")].len(), 24);
        for name in ["sensor", "coolant"] {
            assert_eq!(p.vertex_roles[&format!("loop_{i}.holes.{name}")].len(), 4);
            assert_eq!(p.edge_roles[&format!("loop_{i}.holes.{name}")].len(), 4);
        }
        assert_eq!(p.edge_roles[&format!("loop_{i}.outer")].len(), 16);
    }
    validate(m).unwrap();
    // Cap connectivity is one component; two explicit holes remain and no band
    // cell may connect roots from different named cycles.
    let selected_cap = p.output_roles["cap"]
        .iter()
        .copied()
        .collect::<BTreeSet<_>>();
    let mut reached = BTreeSet::from([*selected_cap.first().unwrap()]);
    loop {
        let n = reached.len();
        for &a in &selected_cap {
            for &b in &selected_cap {
                if reached.contains(&a)
                    && m.faces[&a]
                        .vertices
                        .iter()
                        .filter(|v| m.faces[&b].vertices.contains(v))
                        .count()
                        >= 2
                {
                    reached.insert(b);
                }
            }
        }
        if reached.len() == n {
            break;
        }
    }
    assert_eq!(reached, selected_cap);
    for name in ["sensor", "coolant"] {
        let roots = p.vertex_roles[&format!("loop_0.holes.{name}")]
            .iter()
            .copied()
            .collect::<BTreeSet<_>>();
        for id in &p.output_roles[&format!("hole_bands.{name}")] {
            assert!(
                m.faces[id]
                    .vertices
                    .iter()
                    .filter(|v| source.vertices.contains_key(v))
                    .all(|v| roots.contains(v))
            );
        }
    }
}
#[test]
fn actual_saddle_two_ports_qualified_zero_and_wider_negative_depth_match_independent_targets() {
    let source = source(false);
    let faces = selected(&source);
    assert_eq!(faces.len(), 26);
    let oracle: serde_json::Value =
        serde_json::from_str(include_str!("fixtures/perforated-inset-trace-oracle.json")).unwrap();
    let extended: serde_json::Value = serde_json::from_str(include_str!(
        "fixtures/perforated-inset-qualified-trace-oracle.json"
    ))
    .unwrap();
    for (width, depth, oracle) in [(1. / 16., 0., &oracle), (1. / 8., -1. / 8., &extended)] {
        let p = plan(
            &source,
            &operation(&source, faces.clone(), vec![ring(width, depth)]),
        )
        .unwrap();
        assert!(p.literal_positions);
        let out = evaluate_reference(&p).unwrap();
        check(&out, &p, &source, &faces, 1);
        let expected = oracle
            .as_array()
            .unwrap()
            .iter()
            .filter(|r| r["depth"].as_f64().unwrap() == f64::from(depth))
            .map(|r| (VertexId(r["root"].as_u64().unwrap()), r))
            .collect::<BTreeMap<_, _>>();
        for (&root, &id) in p.vertex_roles["loop_0"]
            .iter()
            .zip(&p.vertex_roles["loop_1"])
        {
            let wanted = expected[&root]["point"].as_array().unwrap();
            let actual = out.vertices[&id];
            for k in 0..3 {
                assert!((f64::from(actual[k]) - wanted[k].as_f64().unwrap()).abs() < 2e-7);
            }
        }
        let index = spatial::SpatialIndex::new(&out).unwrap();
        for x in [-1., 1.] {
            assert!(
                index
                    .ray_cast([x, 0., 3.], [0., 0., -1.])
                    .unwrap()
                    .is_none()
            );
        }
    }
}
#[test]
fn stored_quads_two_rings_preserve_diagonals_and_distinct_named_cycles() {
    let source = source(true);
    let faces = selected(&source);
    assert_eq!(faces.len(), 13);
    let p = plan(
        &source,
        &operation(
            &source,
            faces.clone(),
            vec![ring(3. / 32., 0.), ring(3. / 16., 0.)],
        ),
    )
    .unwrap();
    let out = evaluate_reference(&p).unwrap();
    check(&out, &p, &source, &faces, 2);
    assert_eq!(p.output_roles["band_1"].len(), 24);
    assert_eq!(p.output_roles["band_2"].len(), 24);
    for (&old, &new) in faces.iter().zip(&p.output_roles["cap"]) {
        assert_eq!(
            source.faces[&old].quad_diagonal,
            out.faces[&new].quad_diagonal
        );
    }
}
#[test]
fn rich_shared_fields_sample_before_depth_and_protected_records_stay_exact() {
    let mut source = source(false);
    let faces = selected(&source);
    for (&id, f) in source.faces.iter_mut() {
        f.corner_uvs = f
            .vertices
            .iter()
            .map(|v| {
                let p = source.vertices[v];
                [p[0] / 8., p[1] / 8.]
            })
            .collect();
        source.game_attributes.uv1.insert(
            id,
            f.vertices
                .iter()
                .map(|v| {
                    let p = source.vertices[v];
                    [p[0] / 4., p[1] / 4.]
                })
                .collect(),
        );
        source.game_attributes.colors.insert(
            id,
            f.vertices
                .iter()
                .map(|v| {
                    let p = source.vertices[v];
                    [0.5 + p[0] / 16., 0.5 + p[1] / 16., 0.5 + p[2] / 16., 1.]
                })
                .collect(),
        );
    }
    // All original boundary edges can carry independent signed-zero policies.
    for e in source.edges.values_mut() {
        e.vertices.reverse();
        e.crease = -0.;
    }
    let old = serde_json::to_vec(&source).unwrap();
    let p = plan(
        &source,
        &operation(&source, faces.clone(), vec![ring(1. / 8., -1. / 8.)]),
    )
    .unwrap();
    assert_eq!(serde_json::to_vec(&source).unwrap(), old);
    let out = evaluate_reference(&p).unwrap();
    check(&out, &p, &source, &faces, 1);
    for id in &p.output_roles["untouched"] {
        assert_eq!(
            serde_json::to_vec(&source.game_attributes.uv1[id]).unwrap(),
            serde_json::to_vec(&out.game_attributes.uv1[id]).unwrap()
        );
        assert_eq!(
            serde_json::to_vec(&source.game_attributes.colors[id]).unwrap(),
            serde_json::to_vec(&out.game_attributes.colors[id]).unwrap()
        );
    }
    for (&id, e) in &source.edges {
        if let Some(found) = out.edges.get(&id) {
            assert_eq!(e.vertices, found.vertices);
            assert_eq!(e.seam, found.seam);
            assert_eq!(e.crease.to_bits(), found.crease.to_bits());
        }
    }
    let oracle: serde_json::Value = serde_json::from_str(include_str!(
        "fixtures/perforated-inset-qualified-trace-oracle.json"
    ))
    .unwrap();
    let expected = oracle
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["depth"].as_f64() == Some(-1. / 8.))
        .map(|r| (VertexId(r["root"].as_u64().unwrap()), r))
        .collect::<BTreeMap<_, _>>();
    let samples = p.vertex_roles["loop_0"]
        .iter()
        .zip(&p.vertex_roles["loop_1"])
        .map(|(&root, &new)| (new, &expected[&root]["lifted_point"]))
        .collect::<BTreeMap<_, _>>();
    for id in &p.output_roles["cap"] {
        let f = &out.faces[id];
        for (i, v) in f.vertices.iter().enumerate() {
            let q = samples[v].as_array().unwrap();
            let x = q[0].as_f64().unwrap();
            let y = q[1].as_f64().unwrap();
            let z = q[2].as_f64().unwrap();
            for (a, b) in f.corner_uvs[i].into_iter().zip([x / 8., y / 8.]) {
                assert!((f64::from(a) - b).abs() < 2e-7);
            }
            for (a, b) in out.game_attributes.uv1[id][i]
                .into_iter()
                .zip([x / 4., y / 4.])
            {
                assert!((f64::from(a) - b).abs() < 2e-7);
            }
            for (a, b) in out.game_attributes.colors[id][i].into_iter().zip([
                0.5 + x / 16.,
                0.5 + y / 16.,
                0.5 + z / 16.,
                1.,
            ]) {
                assert!((f64::from(a) - b).abs() < 2e-7);
            }
        }
    }
}
fn rejected(m: &PolyMesh, op: Operation) {
    let before = serde_json::to_vec(m).unwrap();
    assert!(plan(m, &op).is_err());
    assert_eq!(before, serde_json::to_vec(m).unwrap());
}
#[test]
fn invalid_width_depth_cycles_channels_and_protected_edges_reject_atomically() {
    let source = source(false);
    let faces = selected(&source);
    for rings in [
        vec![],
        vec![ring(0., 0.)],
        vec![ring(-0.1, 0.)],
        vec![ring(f32::NAN, 0.)],
        vec![ring(1. / 16., f32::INFINITY)],
        vec![ring(0.25, 0.)],
        vec![ring(1. / 16., -0.25)],
        vec![ring(1. / 16., 0.), ring(1. / 32., 0.)],
        vec![ring(1. / 32., 0.), ring(1. / 16., 0.)],
    ] {
        rejected(&source, operation(&source, faces.clone(), rings));
    }
    let mut op = operation(&source, faces.clone(), vec![ring(1. / 16., 0.)]);
    let Operation::InsetPerforatedSurfaceRegion { holes, .. } = &mut op else {
        unreachable!()
    };
    holes.pop();
    rejected(&source, op);
    let mut op = operation(&source, faces.clone(), vec![ring(1. / 16., 0.)]);
    let Operation::InsetPerforatedSurfaceRegion { holes, .. } = &mut op else {
        unreachable!()
    };
    holes[1].edges = holes[0].edges.clone();
    rejected(&source, op);
    let mut op = operation(&source, faces.clone(), vec![ring(1. / 16., 0.)]);
    let Operation::InsetPerforatedSurfaceRegion { params, .. } = &mut op else {
        unreachable!()
    };
    params.direction = [0., 0., 0.];
    rejected(&source, op);
    let mut protected = source.clone();
    let edge = *protected
        .edges
        .iter()
        .find(|(_, e)| {
            faces
                .iter()
                .filter(|&&face| {
                    e.vertices
                        .iter()
                        .all(|v| protected.faces[&face].vertices.contains(v))
                })
                .count()
                == 2
        })
        .unwrap()
        .0;
    protected.edges.get_mut(&edge).unwrap().seam = true;
    rejected(
        &protected,
        operation(&protected, faces.clone(), vec![ring(1. / 16., 0.)]),
    );
    let mut fields = source.clone();
    fields
        .game_attributes
        .uv1
        .insert(faces[0], vec![[0., 0.]; 3]);
    rejected(
        &fields,
        operation(&fields, faces.clone(), vec![ring(1. / 16., 0.)]),
    );
    let mut fields = source.clone();
    fields.faces.get_mut(&faces[0]).unwrap().corner_uvs[0][0] = 1.;
    rejected(
        &fields,
        operation(&fields, faces.clone(), vec![ring(1. / 16., 0.)]),
    );
}
#[test]
fn protected_internal_triangle_contact_rejects_and_legacy_disk_output_remains_exact() {
    let source = source(false);
    let faces = selected(&source);
    let params = indexed_surface::Params {
        positions: vec![
            [0., -0.125, -1. / 64.],
            [0., 0.125, -1. / 64.],
            [0., 0., 1. / 64.],
        ],
        faces: vec![vec![0, 1, 2]],
        face_groups: BTreeMap::new(),
        vertex_groups: BTreeMap::new(),
        coordinate_bound: 8.,
        max_rounding_error: 0.,
        material: 9,
    };
    let source_with_obstacle = evaluate_reference(
        &plan(
            &source,
            &Operation::IndexedSurface {
                params: Box::new(params),
            },
        )
        .unwrap(),
    )
    .unwrap();
    rejected(
        &source_with_obstacle,
        operation(
            &source_with_obstacle,
            faces.clone(),
            vec![ring(1. / 16., -1. / 32.)],
        ),
    );
    let controls: serde_json::Value = serde_json::from_str(include_str!(
        "fixtures/perforated-inset-legacy-disk-controls.json"
    ))
    .unwrap();
    let selected = serde_json::from_value(controls["faces"].clone()).unwrap();
    let params = serde_json::from_value(controls["params"].clone()).unwrap();
    let p = plan(
        &source,
        &Operation::InsetSurfaceRegion {
            faces: selected,
            params,
        },
    )
    .unwrap();
    assert!(!p.literal_positions);
    let expected: PolyMesh = serde_json::from_str(include_str!(
        "fixtures/perforated-inset-legacy-disk.mesh.json"
    ))
    .unwrap();
    assert_eq!(
        serde_json::to_vec(&evaluate_reference(&p).unwrap()).unwrap(),
        serde_json::to_vec(&expected).unwrap()
    );
}
#[test]
fn unrelated_attributed_signed_zero_vertices_remain_literal_and_allocation_failure_is_atomic() {
    let source = source(false);
    let faces = selected(&source);
    let params = indexed_surface::Params {
        positions: vec![[8., 0., 0.], [9., 0., 0.], [8., 1., 0.]],
        faces: vec![vec![0, 1, 2]],
        face_groups: BTreeMap::new(),
        vertex_groups: BTreeMap::new(),
        coordinate_bound: 16.,
        max_rounding_error: 0.,
        material: 17,
    };
    let mut richer = evaluate_reference(
        &plan(
            &source,
            &Operation::IndexedSurface {
                params: Box::new(params),
            },
        )
        .unwrap(),
    )
    .unwrap();
    let extra = *richer
        .faces
        .keys()
        .find(|&&id| !source.faces.contains_key(&id))
        .unwrap();
    for p in richer.vertices.values_mut() {
        for x in p {
            if *x == 0. {
                *x = -0.;
            }
        }
    }
    richer.faces.get_mut(&extra).unwrap().corner_uvs = vec![[-0., 0.25], [0.25, 0.5], [0.5, 0.75]];
    richer
        .game_attributes
        .uv1
        .insert(extra, vec![[-0., 0.5], [0.5, 0.75], [0.75, 1.]]);
    richer.game_attributes.colors.insert(
        extra,
        vec![
            [-0., 0.25, 0.5, 1.],
            [0.25, 0.5, 0.75, 1.],
            [0.5, 0.75, 1., 1.],
        ],
    );
    validate(&richer).unwrap();
    let p = plan(
        &richer,
        &operation(&richer, faces.clone(), vec![ring(1. / 16., 0.)]),
    )
    .unwrap();
    assert!(p.literal_positions);
    let out = evaluate_reference(&p).unwrap();
    for (v, q) in &richer.vertices {
        assert_eq!(q.map(f32::to_bits), out.vertices[v].map(f32::to_bits));
    }
    assert_eq!(
        serde_json::to_vec(&richer.faces[&extra]).unwrap(),
        serde_json::to_vec(&out.faces[&extra]).unwrap()
    );
    assert_eq!(
        serde_json::to_vec(&richer.game_attributes.uv1[&extra]).unwrap(),
        serde_json::to_vec(&out.game_attributes.uv1[&extra]).unwrap()
    );
    assert_eq!(
        serde_json::to_vec(&richer.game_attributes.colors[&extra]).unwrap(),
        serde_json::to_vec(&out.game_attributes.colors[&extra]).unwrap()
    );
    let mut exhausted = source.clone();
    exhausted.next_id = u64::MAX;
    rejected(
        &exhausted,
        operation(&exhausted, faces, vec![ring(1. / 16., 0.)]),
    );
}

#[test]
fn inner_name_outer_cannot_overwrite_the_derived_outer_cycle() {
    let source = source(false);
    let faces = selected(&source);
    let mut op = operation(&source, faces, vec![ring(1. / 16., 0.)]);
    let Operation::InsetPerforatedSurfaceRegion { holes, .. } = &mut op else {
        unreachable!()
    };
    holes[0].name = "outer".into();
    let p = plan(&source, &op).unwrap();
    assert_eq!(p.vertex_roles["loop_0.outer"].len(), 16);
    assert_eq!(p.vertex_roles["loop_0.holes.outer"].len(), 4);
    assert_eq!(p.output_roles["hole_bands.outer"].len(), 4);
}

#[test]
fn original_thin_curved_targets_remain_frozen_publication_rejections() {
    let witness: serde_json::Value = serde_json::from_str(include_str!(
        "fixtures/perforated-inset-rejected-publication.json"
    ))
    .unwrap();
    for case in witness["cases"].as_array().unwrap() {
        let source = source(case["quads"].as_bool().unwrap());
        let op: Operation = serde_json::from_value(case["operation"].clone()).unwrap();
        let before = serde_json::to_vec(&source).unwrap();
        let error = plan(&source, &op)
            .err()
            .expect("original thin target was wrongly admitted");
        assert!(
            error
                .to_string()
                .contains("dimension-relative f32 placement"),
            "{error}"
        );
        let message = error.to_string();
        let fields = message
            .split_whitespace()
            .filter_map(|token| token.split_once('='))
            .collect::<BTreeMap<_, _>>();
        let number = |name: &str| fields[name].parse::<f64>().unwrap();
        assert!(number("axis") < 3.);
        assert!(number("error") > number("max_error"));
        assert_eq!(number("max_error"), number("local_feature") * 2e-6);
        assert_eq!(
            number("error"),
            (number("target") - number("rounded")).abs()
        );
        assert_eq!(before, serde_json::to_vec(&source).unwrap());
    }
}
