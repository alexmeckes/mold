use mesh_model::*;
use std::collections::BTreeMap;

fn cube() -> PolyMesh {
    evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box { size: [2.; 3] }),
        )
        .unwrap(),
    )
    .unwrap()
}
fn rim(mesh: &PolyMesh) -> (FaceId, Vec<EdgeId>) {
    let (&fid, face) = mesh
        .faces
        .iter()
        .find(|(_, f)| f.vertices.iter().all(|v| mesh.vertices[v][2] == 1.))
        .unwrap();
    let edges = face
        .boundary_corner_pairs()
        .unwrap()
        .into_iter()
        .map(|(a, b)| {
            let mut pair = [face.vertices[a], face.vertices[b]];
            pair.sort();
            *mesh
                .edges
                .iter()
                .find(|(_, e)| {
                    let mut p = e.vertices;
                    p.sort();
                    p == pair
                })
                .unwrap()
                .0
        })
        .collect();
    (fid, edges)
}
fn profile() -> Vec<[f32; 2]> {
    vec![
        [0., 1.],
        [0., 0.75],
        [0.25, 0.75],
        [0.25, 0.25],
        [0.75, 0.25],
        [1., 0.],
    ]
}
fn operation(face: FaceId, edges: &[EdgeId], profile: Vec<[f32; 2]>, width: f32) -> Operation {
    Operation::CustomProfileBevel {
        edges: edges.to_vec(),
        reference_face: face,
        width,
        profile,
    }
}
fn closed(mesh: &PolyMesh) {
    validate(mesh).unwrap();
    let mut counts = BTreeMap::new();
    for f in mesh.faces.values() {
        for (a, b) in f.boundary_corner_pairs().unwrap() {
            let mut pair = [f.vertices[a], f.vertices[b]];
            pair.sort();
            *counts.entry(pair).or_insert(0) += 1;
        }
    }
    assert!(counts.values().all(|n| *n == 2));
}
fn volume(mesh: &PolyMesh) -> f64 {
    let t = triangulate(mesh).unwrap().mesh;
    t.triangles
        .iter()
        .map(|tri| {
            let [a, b, c] = tri.map(|i| t.positions[i as usize].map(f64::from));
            (a[0] * (b[1] * c[2] - b[2] * c[1])
                + a[1] * (b[2] * c[0] - b[0] * c[2])
                + a[2] * (b[0] * c[1] - b[1] * c[0]))
                / 6.
        })
        .sum()
}
// Integrate the independently known rectangular horizontal sections. Two
// adjacent edges leave (2-w*x)^2; a closed rim leaves (2-2*w*x)^2.
fn removed_volume(profile: &[[f32; 2]], width: f64, count: usize) -> f64 {
    profile
        .windows(2)
        .map(|pair| {
            let [x0, y0] = pair[0].map(f64::from);
            let [x1, y1] = pair[1].map(f64::from);
            let average_x = (x0 + x1) / 2.;
            let average_x2 = (x0 * x0 + x0 * x1 + x1 * x1) / 3.;
            width
                * (y0 - y1)
                * match count {
                    1 => 2. * width * average_x,
                    2 => 4. * width * average_x - width * width * average_x2,
                    3 => 6. * width * average_x - 2. * width * width * average_x2,
                    4 => 8. * width * average_x - 4. * width * width * average_x2,
                    _ => unreachable!(),
                }
        })
        .sum()
}
#[test]
fn authored_steps_single_adjacent_chain_and_closed_rim_match_independent_volume() {
    let source = cube();
    let (face, edges) = rim(&source);
    for count in [1, 2, 3, 4] {
        let p = plan(&source, &operation(face, &edges[..count], profile(), 0.25)).unwrap();
        let out = evaluate_reference(&p).unwrap();
        closed(&out);
        assert_eq!(p.output_roles["bevel_faces"].len(), count * 5);
        assert_eq!(
            p.output_roles["termination_faces"].len(),
            match count {
                4 => 0,
                3 => 1,
                _ => 2,
            }
        );
        for band in 0..5 {
            assert_eq!(p.output_roles[&format!("profile_band_{band}")].len(), count);
        }
        let expected = 8. - removed_volume(&profile(), 0.25, count);
        assert!(
            (volume(&out) - expected).abs() < 1e-7,
            "{count}: {} != {expected}",
            volume(&out)
        );
        // Authored ledges, including the vertical first band, survive exactly.
        for sample in profile() {
            assert!(
                p.output_roles["bevel_faces"]
                    .iter()
                    .flat_map(|f| &out.faces[f].vertices)
                    .any(|v| {
                        let p = out.vertices[v];
                        let first = &source.edges[&edges[0]];
                        let a = source.vertices[&first.vertices[0]];
                        let b = source.vertices[&first.vertices[1]];
                        let inward = if a[0] == b[0] {
                            1. - a[0].signum() * p[0]
                        } else {
                            1. - a[1].signum() * p[1]
                        };
                        (inward - 0.25 * sample[0]).abs() < 1e-7
                            && (p[2] - (1. - 0.25 * sample[1])).abs() < 1e-7
                    })
            );
        }
        let mut reverse = edges[..count].to_vec();
        reverse.reverse();
        assert_eq!(
            p,
            plan(&source, &operation(face, &reverse, profile(), 0.25)).unwrap()
        );
    }
}
#[test]
fn crossing_disconnected_collapse_precision_and_protected_edges_reject_without_mutation() {
    let source = cube();
    let original = source.clone();
    let (face, edges) = rim(&source);
    for bad in [
        vec![[0., 1.], [0.5, 0.5], [0.25, 0.25], [1., 0.]],
        vec![[0., 1.], [0., 1.], [1., 0.]],
        vec![[0., 1.], [0.5, 1.1], [1., 0.]],
        vec![[0., 1.], [f32::NAN, 0.5], [1., 0.]],
        vec![[0., 1.], [0.0000001, 0.5], [1., 0.]],
    ] {
        assert!(plan(&source, &operation(face, &edges[..2], bad, 0.25)).is_err());
    }
    assert!(
        plan(
            &source,
            &operation(face, &[edges[0], edges[2]], profile(), 0.25)
        )
        .is_err()
    );
    for width in [0., -0.25, 0.5, f32::NAN, f32::INFINITY] {
        assert!(plan(&source, &operation(face, &edges[..2], profile(), width)).is_err());
    }
    let mut shifted = source.clone();
    for p in shifted.vertices.values_mut() {
        for x in p {
            *x += 10000.;
        }
    }
    assert!(plan(&shifted, &operation(face, &edges[..2], profile(), 0.1)).is_err());
    let mut creased = source.clone();
    creased.edges.get_mut(&edges[0]).unwrap().crease = 0.5;
    assert!(plan(&creased, &operation(face, &edges[..2], profile(), 0.25)).is_err());
    // Width-relative rounding would admit 1e-8 world error here, but this
    // deliberately thin cell requires an approximately 1e-11 error bound.
    assert!(
        plan(
            &source,
            &operation(
                face,
                &edges[..2],
                vec![[0., 1.], [0.00001, 0.5], [1., 0.]],
                0.1
            )
        )
        .is_err()
    );
    assert_eq!(source, original);
}
#[test]
fn retained_affine_charts_generated_policy_and_provenance() {
    let mut source = cube();
    let (face, edges) = rim(&source);
    for (&id, f) in &mut source.faces {
        f.material = id.0 as u32;
        f.shading = FaceShading::Smooth;
        f.corner_uvs = f
            .vertices
            .iter()
            .map(|v| {
                let p = source.vertices[v];
                [p[0] + p[2], p[1] - p[2]]
            })
            .collect();
        source.game_attributes.uv1.insert(
            id,
            f.vertices
                .iter()
                .map(|v| {
                    let p = source.vertices[v];
                    [2. * p[0], 3. * p[1] + p[2]]
                })
                .collect(),
        );
        source.game_attributes.colors.insert(
            id,
            f.vertices
                .iter()
                .map(|v| {
                    let p = source.vertices[v];
                    [(p[0] + 1.) / 2., (p[1] + 1.) / 2., (p[2] + 1.) / 2., 1.]
                })
                .collect(),
        );
    }
    for e in source.edges.values_mut() {
        e.seam = true;
    }
    let p = plan(&source, &operation(face, &edges[..2], profile(), 0.25)).unwrap();
    let out = evaluate_reference(&p).unwrap();
    closed(&out);
    for &id in &p.output_roles["modified_faces"] {
        assert_eq!(out.faces[&id].material, source.faces[&id].material);
        assert_eq!(p.provenance[&id], vec![id]);
        for (index, v) in out.faces[&id].vertices.iter().enumerate() {
            let p = out.vertices[v];
            assert_eq!(out.faces[&id].corner_uvs[index], [p[0] + p[2], p[1] - p[2]]);
            assert_eq!(
                out.game_attributes.uv1[&id][index],
                [2. * p[0], 3. * p[1] + p[2]]
            );
            assert_eq!(
                out.game_attributes.colors[&id][index],
                [(p[0] + 1.) / 2., (p[1] + 1.) / 2., (p[2] + 1.) / 2., 1.]
            );
        }
    }
    for &id in &p.output_roles["bevel_faces"] {
        assert_eq!(out.faces[&id].material, source.faces[&face].material);
        assert_eq!(out.faces[&id].shading, FaceShading::Smooth);
        assert_eq!(out.game_attributes.uv1[&id], out.faces[&id].corner_uvs);
        assert_eq!(out.game_attributes.colors[&id], vec![[0.5, 0.5, 1., 1.]; 4]);
        let f = &out.faces[&id];
        for i in 0..f.vertices.len() {
            let j = (i + 1) % f.vertices.len();
            let a = out.vertices[&f.vertices[i]];
            let b = out.vertices[&f.vertices[j]];
            let world_length2 = (0..3)
                .map(|k| (a[k] as f64 - b[k] as f64).powi(2))
                .sum::<f64>();
            let chart_length2 = (0..2)
                .map(|k| (f.corner_uvs[i][k] as f64 - f.corner_uvs[j][k] as f64).powi(2))
                .sum::<f64>();
            assert!((world_length2 - chart_length2).abs() < 1e-6);
        }
        assert_eq!(p.provenance[&id].len(), 2);
        assert!(p.provenance[&id].contains(&face));
    }
    for (&id, f) in &source.faces {
        if !p.output_roles["modified_faces"].contains(&id) {
            assert_eq!(&out.faces[&id], f);
            assert_eq!(
                out.game_attributes.uv1[&id],
                source.game_attributes.uv1[&id]
            );
            assert_eq!(
                out.game_attributes.colors[&id],
                source.game_attributes.colors[&id]
            );
        }
    }
    assert!(out.edges.values().all(|e| e.seam));
    let mut missing = source.clone();
    missing.game_attributes.uv1.remove(&face);
    assert!(plan(&missing, &operation(face, &edges[..2], profile(), 0.25)).is_err());
}

#[test]
fn explicit_reference_orients_the_asymmetric_profile_on_every_box_side() {
    let source = cube();
    for (&face, f) in &source.faces {
        let edges = f
            .boundary_corner_pairs()
            .unwrap()
            .into_iter()
            .map(|(a, b)| {
                let mut pair = [f.vertices[a], f.vertices[b]];
                pair.sort();
                *source
                    .edges
                    .iter()
                    .find(|(_, e)| {
                        let mut p = e.vertices;
                        p.sort();
                        p == pair
                    })
                    .unwrap()
                    .0
            })
            .collect::<Vec<_>>();
        let p = plan(&source, &operation(face, &edges, profile(), 0.125)).unwrap();
        let out = evaluate_reference(&p).unwrap();
        closed(&out);
        assert!((volume(&out) - (8. - removed_volume(&profile(), 0.125, 4))).abs() < 1e-7);
        assert!(p.output_roles["termination_faces"].is_empty());
    }
}

#[test]
fn resource_limits_precede_source_validation() {
    let mut source = cube();
    let (face, edges) = rim(&source);
    // Intentionally invalid repeated corners would fail source validation. The
    // operation-specific input budget must win before that derived work runs.
    source.faces.get_mut(&face).unwrap().vertices = vec![VertexId(1); 32769];
    let error = plan(&source, &operation(face, &edges, profile(), 0.125)).unwrap_err();
    assert!(error.to_string().contains("source budget"), "{error}");
}

#[test]
fn exactly_representable_large_translation_rejects_final_feature_conditioning() {
    let source = cube();
    let (face, edges) = rim(&source);
    let edge = *edges
        .iter()
        .find(|id| {
            let e = &source.edges[id];
            source.vertices[&e.vertices[0]][0] != source.vertices[&e.vertices[1]][0]
        })
        .unwrap();
    let samples = vec![
        [0., 1.],
        [1. / 1024., 0.75],
        [0.25, 0.75],
        [0.25, 0.25],
        [0.75, 0.25],
        [1., 0.],
    ];
    let baseline = evaluate_reference(
        &plan(&source, &operation(face, &[edge], samples.clone(), 0.25)).unwrap(),
    )
    .unwrap();
    let shift = 1_048_576.;
    for p in baseline.vertices.values() {
        let ideal = [p[0] as f64 + shift, p[1] as f64, p[2] as f64];
        assert_eq!(
            ideal.map(|x| x as f32 as f64),
            ideal,
            "fixture must isolate conditioning from rounding"
        );
    }
    let mut shifted = source.clone();
    for p in shifted.vertices.values_mut() {
        p[0] += shift as f32;
    }
    let error = plan(&shifted, &operation(face, &[edge], samples, 0.25)).unwrap_err();
    assert!(error.to_string().contains("conditioning"), "{error}");
}
