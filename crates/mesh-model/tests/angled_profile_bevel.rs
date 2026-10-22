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
    Operation::AngledProfileBevel {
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

// An anisotropically tapered box: z in [-2,2], x half-width
// 2 + (2-z)/4 and y half-width 2 + (2-z)/8. All six faces are
// planar; the four side/reference angles are genuinely nonorthogonal and
// unequal. Coordinates are exact f32 dyadics rather than a planner oracle.
fn tapered_box() -> PolyMesh {
    let mut mesh = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box { size: [4.; 3] }),
        )
        .unwrap(),
    )
    .unwrap();
    for p in mesh.vertices.values_mut() {
        p[0] *= 1. + (2. - p[2]) / 8.;
        p[1] *= 1. + (2. - p[2]) / 16.;
    }
    // Tapering changes the face's shape; install new affine planar charts.
    for f in mesh.faces.values_mut() {
        f.corner_uvs = f
            .vertices
            .iter()
            .map(|v| {
                let p = mesh.vertices[v];
                [p[0] + p[2], p[1] - p[2]]
            })
            .collect();
    }
    mesh
}
fn top_rim(source: &PolyMesh) -> (FaceId, Vec<EdgeId>) {
    let (&face, f) = source
        .faces
        .iter()
        .find(|(_, f)| f.vertices.iter().all(|v| source.vertices[v][2] == 2.))
        .unwrap();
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
        .collect();
    (face, edges)
}
fn tapered_removed(samples: &[[f32; 2]], width: f64, nx: usize, ny: usize) -> f64 {
    let (a, b) = (0.25_f64, 0.125_f64);
    let (sx, sy) = ((1. + a * a).sqrt(), (1. + b * b).sqrt());
    samples
        .windows(2)
        .map(|pair| {
            let [x0, y0] = pair[0].map(f64::from);
            let [x1, y1] = pair[1].map(f64::from);
            let ex = (x0 + x1) / 2.;
            let exx = (x0 * x0 + x0 * x1 + x1 * x1) / 3.;
            let exy = (2. * x0 * y0 + x0 * y1 + x1 * y0 + 2. * x1 * y1) / 6.;
            width
                * (y0 - y1)
                * (2.
                    * width
                    * (nx as f64 * sx * (2. * ex + b * width * exy)
                        + ny as f64 * sy * (2. * ex + a * width * exy))
                    - (nx * ny) as f64 * width * width * sx * sy * exx)
        })
        .sum()
}
#[test]
fn unequal_angled_rim_sections_miters_terminations_and_independent_volume() {
    let source = tapered_box();
    validate(&source).unwrap();
    let (face, edges) = top_rim(&source);
    let source_volume = 64. + 64. * (0.25 + 0.125) + 256. * 0.25 * 0.125 / 3.;
    assert!((volume(&source) - source_volume).abs() < 1e-10);
    for count in 1..=4 {
        let width = 0.125;
        let p = plan(&source, &operation(face, &edges[..count], profile(), width)).unwrap();
        let out = evaluate_reference(&p).unwrap();
        closed(&out);
        let nx = edges[..count]
            .iter()
            .filter(|id| {
                let e = &source.edges[id];
                source.vertices[&e.vertices[0]][0] == source.vertices[&e.vertices[1]][0]
            })
            .count();
        let expected = source_volume - tapered_removed(&profile(), width as f64, nx, count - nx);
        assert!(
            (volume(&out) - expected).abs() < 3e-6,
            "{count}: {} != {expected}",
            volume(&out)
        );
        assert_eq!(
            p.output_roles["termination_faces"].len(),
            match count {
                4 => 0,
                3 => 1,
                _ => 2,
            }
        );
        // Independently evaluate signed offsets in the original analytic
        // side planes. Every quad's two levels retain exactly its authored
        // x,y values; no old orthogonal formula can satisfy these checks.
        for (band, samples) in profile().windows(2).enumerate() {
            for id in &p.output_roles[&format!("profile_band_{band}")] {
                let parents = &p.provenance[id];
                let side = *parents.iter().find(|id| **id != face).unwrap();
                let f = &source.faces[&side];
                let x_sign = source.vertices[&f.vertices[0]][0].signum();
                let is_x = f.vertices.iter().all(|v| {
                    let q = source.vertices[v];
                    (x_sign * q[0] + 0.25 * q[2] - 2.5).abs() < 1e-6
                });
                let k = if is_x { 0 } else { 1 };
                let slope = if is_x { 0.25_f64 } else { 0.125_f64 };
                let sign = source.vertices[&f.vertices[0]][k].signum() as f64;
                let constant = 2. + 2. * slope;
                let norm = (1. + slope * slope).sqrt();
                for (j, v) in out.faces[id].vertices.iter().enumerate() {
                    let q = out.vertices[v].map(f64::from);
                    let expected = samples[usize::from(j >= 2)];
                    let x = (constant - sign * q[k] - slope * q[2]) / norm / (width as f64);
                    let y = (2. - q[2]) / (width as f64);
                    assert!((x - expected[0] as f64).abs() < 2e-6, "{x:?} {expected:?}");
                    assert!((y - expected[1] as f64).abs() < 2e-6);
                }
            }
        }
        // End polygons remain precisely in their authored source planes.
        for id in &p.output_roles["termination_faces"] {
            let f = &source.faces[id];
            let a = source.vertices[&f.vertices[0]].map(f64::from);
            let b = source.vertices[&f.vertices[1]].map(f64::from);
            let c = source.vertices[&f.vertices[2]].map(f64::from);
            let ab = std::array::from_fn::<_, 3, _>(|k| b[k] - a[k]);
            let ac = std::array::from_fn::<_, 3, _>(|k| c[k] - a[k]);
            let n = [
                ab[1] * ac[2] - ab[2] * ac[1],
                ab[2] * ac[0] - ab[0] * ac[2],
                ab[0] * ac[1] - ab[1] * ac[0],
            ];
            for v in &out.faces[id].vertices {
                let q = out.vertices[v];
                assert!(
                    (0..3)
                        .map(|k| n[k] * (q[k] as f64 - a[k]))
                        .sum::<f64>()
                        .abs()
                        < 2e-5
                );
            }
        }
        let mut reverse = edges[..count].to_vec();
        reverse.reverse();
        assert_eq!(
            p,
            plan(&source, &operation(face, &reverse, profile(), width)).unwrap()
        );
    }
    // The original operation intentionally retains its orthogonal contract.
    assert!(
        plan(
            &source,
            &Operation::CustomProfileBevel {
                edges,
                reference_face: face,
                width: 0.125,
                profile: profile()
            }
        )
        .is_err()
    );
}

#[test]
fn angled_retained_affine_optional_fields_and_nonaffine_rejections() {
    let mut source = tapered_box();
    let (face, edges) = top_rim(&source);
    for (&id, f) in &mut source.faces {
        f.material = id.0 as u32;
        f.shading = FaceShading::Smooth;
        source.game_attributes.uv1.insert(
            id,
            f.vertices
                .iter()
                .map(|v| {
                    let q = source.vertices[v];
                    [2. * q[0] + q[2], 3. * q[1] - q[2]]
                })
                .collect(),
        );
        source.game_attributes.colors.insert(
            id,
            f.vertices
                .iter()
                .map(|v| {
                    let q = source.vertices[v];
                    [(q[0] + 4.) / 8., (q[1] + 4.) / 8., (q[2] + 4.) / 8., 1.]
                })
                .collect(),
        );
    }
    for e in source.edges.values_mut() {
        e.seam = true;
    }
    let p = plan(&source, &operation(face, &edges[..2], profile(), 0.125)).unwrap();
    let out = evaluate_reference(&p).unwrap();
    closed(&out);
    for id in &p.output_roles["modified_faces"] {
        let f = &out.faces[id];
        assert_eq!(f.material, source.faces[id].material);
        assert_eq!(f.shading, source.faces[id].shading);
        assert_eq!(p.provenance[id], vec![*id]);
        for (i, v) in f.vertices.iter().enumerate() {
            let q = out.vertices[v];
            for k in 0..2 {
                let expected = [q[0] + q[2], q[1] - q[2]][k];
                assert!((f.corner_uvs[i][k] - expected).abs() < 8e-7);
                let expected = [2. * q[0] + q[2], 3. * q[1] - q[2]][k];
                assert!((out.game_attributes.uv1[id][i][k] - expected).abs() < 1e-6);
            }
            for (k, value) in q.iter().enumerate() {
                assert!((out.game_attributes.colors[id][i][k] - (value + 4.) / 8.).abs() < 1e-7);
            }
        }
    }
    for id in &p.output_roles["bevel_faces"] {
        assert_eq!(out.faces[id].material, source.faces[&face].material);
        assert_eq!(out.faces[id].shading, FaceShading::Smooth);
        assert_eq!(out.game_attributes.uv1[id], out.faces[id].corner_uvs);
        assert_eq!(
            out.game_attributes.colors[id],
            vec![[0.5, 0.5, 0.75, 1.]; 4]
        );
        assert_eq!(p.provenance[id].len(), 2);
    }
    assert!(out.edges.values().all(|e| e.seam));
    for channel in 0..3 {
        let mut nonaffine = source.clone();
        match channel {
            0 => nonaffine.faces.get_mut(&face).unwrap().corner_uvs[0][0] += 0.1,
            1 => nonaffine.game_attributes.uv1.get_mut(&face).unwrap()[0][0] += 0.1,
            _ => nonaffine.game_attributes.colors.get_mut(&face).unwrap()[0][0] += 0.1,
        }
        assert!(plan(&nonaffine, &operation(face, &edges[..2], profile(), 0.125)).is_err());
    }
}

#[test]
fn angled_topology_dihedral_miter_and_remote_support_reject() {
    let source = cube();
    let (face, edges) = rim(&source);
    let triangulated = evaluate_reference(
        &plan(
            &source,
            &Operation::TriangulateFaces {
                faces: source
                    .faces
                    .keys()
                    .copied()
                    .filter(|id| *id != face)
                    .collect(),
            },
        )
        .unwrap(),
    )
    .unwrap();
    assert!(plan(&triangulated, &operation(face, &edges, profile(), 0.125)).is_err());
    let side = *source
        .faces
        .iter()
        .find(|(id, f)| **id != face && f.vertices.iter().any(|v| source.vertices[v][2] == 1.))
        .unwrap()
        .0;
    let open =
        evaluate_reference(&plan(&source, &Operation::DeleteFaces { faces: vec![side] }).unwrap())
            .unwrap();
    assert!(plan(&open, &operation(face, &edges, profile(), 0.125)).is_err());
    // A nearly tangent side to the reference gives an unstable dihedral.
    let mut flat = tapered_box();
    let (top, flat_edges) = top_rim(&flat);
    for q in flat.vertices.values_mut() {
        q[2] *= 1e-5;
    }
    // Reproject charts after this deliberate geometry change.
    for f in flat.faces.values_mut() {
        f.corner_uvs = vec![[0.; 2]; f.vertices.len()];
    }
    assert!(plan(&flat, &operation(top, &flat_edges, profile(), 0.0000001)).is_err());
    let mut concave = source.clone();
    let v = *concave
        .vertices
        .iter()
        .find(|(_, p)| **p == [1., 1., -1.])
        .unwrap()
        .0;
    concave.vertices.get_mut(&v).unwrap()[0] = -0.5;
    assert!(plan(&concave, &operation(face, &edges, profile(), 0.125)).is_err());
}

#[test]
fn sheared_boxes_check_acute_obtuse_rims_and_tiny_termination_cell_rejection() {
    // An admissible shear has unequal side angles and both acute/obtuse
    // dihedrals, while its initial vertical profile ledge lies on an exactly
    // representable source rail. Every open-chain length and the rim pass.
    let mut simple = cube();
    let (top, rim) = rim(&simple);
    for q in simple.vertices.values_mut() {
        let [x, y, z] = *q;
        *q = [x + 0.5 * z, y + 0.25 * z, z];
    }
    for count in 1..=4 {
        let out = evaluate_reference(
            &plan(&simple, &operation(top, &rim[..count], profile(), 0.125)).unwrap(),
        )
        .unwrap();
        closed(&out);
    }
    let mut rejected_termination_cells = 0;
    let mut source = cube();
    for q in source.vertices.values_mut() {
        let [x, y, z] = *q;
        *q = [x + 0.5 * z, y + 0.25 * x, z + 0.125 * y];
    }
    validate(&source).unwrap();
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
        for count in [1, 2, 4] {
            let p = match plan(&source, &operation(face, &edges[..count], profile(), 0.125)) {
                Ok(p) => p,
                Err(error) if count != 4 && error.to_string().contains("final triangle cell") => {
                    // On some fully tilted open ends, f32 rounding turns
                    // mathematically collinear first-ledge/source-rail points
                    // into a tiny triangulation ear. Its original f64 altitude
                    // is zero, so publishing it would violate the cell audit.
                    rejected_termination_cells += 1;
                    continue;
                }
                Err(error) => panic!("face={face:?} count={count}: {error}"),
            };
            let out = evaluate_reference(&p).unwrap();
            closed(&out);
            assert!(volume(&out) > 0.);
            assert!(volume(&out) < volume(&source));
            assert_eq!(p.output_roles["bevel_faces"].len(), count * 5);
        }
    }
    assert!(rejected_termination_cells > 0);
}

// Append a disconnected closed box with explicit ID remapping. This builds
// independent collision/conditioning fixtures; no modeling operation computes
// the expected bevel geometry.
fn append_box(source: &mut PolyMesh, size: [f32; 3], offset: [f32; 3]) {
    let body = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box { size }),
        )
        .unwrap(),
    )
    .unwrap();
    let base = source.next_id;
    for (id, p) in body.vertices {
        source.vertices.insert(
            VertexId(id.0 + base),
            std::array::from_fn(|k| p[k] + offset[k]),
        );
    }
    for (id, mut f) in body.faces {
        f.vertices = f
            .vertices
            .into_iter()
            .map(|v| VertexId(v.0 + base))
            .collect();
        source.faces.insert(FaceId(id.0 + base), f);
    }
    for (id, mut e) in body.edges {
        e.vertices = e.vertices.map(|v| VertexId(v.0 + base));
        source.edges.insert(EdgeId(id.0 + base), e);
    }
    source.next_id = base + body.next_id;
}
#[test]
fn remote_contacts_and_original_source_coordinate_conditioning_are_audited() {
    let mut contact = cube();
    let (face, edges) = rim(&contact);
    append_box(
        &mut contact,
        [0.03125, 0.125, 0.03125],
        [0.9375, 0.375, 0.875],
    );
    validate(&contact).unwrap();
    let error = plan(&contact, &operation(face, &edges, profile(), 0.25)).unwrap_err();
    assert!(matches!(error, ModelError::Intersection { .. }), "{error}");
    let mut remote = cube();
    append_box(&mut remote, [0.5, 0.5, 2.], [0., 0., -1_048_576.]);
    validate(&remote).unwrap();
    let samples = vec![
        [0., 1.],
        [1. / 1024., 0.75],
        [0.25, 0.75],
        [0.25, 0.25],
        [0.75, 0.25],
        [1., 0.],
    ];
    let (face, edges) = rim(&remote);
    let error = plan(&remote, &operation(face, &edges[..1], samples, 0.25)).unwrap_err();
    assert!(error.to_string().contains("conditioning"), "{error}");
}
