use mesh_model::variable_profile_bevel::{VariableProfileBevelParams, VertexBevelWidth};
use mesh_model::*;
use std::collections::{BTreeMap, BTreeSet};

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
fn rim(mesh: &PolyMesh) -> (FaceId, Vec<VertexId>, Vec<EdgeId>) {
    let (&face, f) = mesh
        .faces
        .iter()
        .find(|(_, f)| f.vertices.iter().all(|v| mesh.vertices[v][2] == 1.))
        .unwrap();
    let edges = f
        .boundary_corner_pairs()
        .unwrap()
        .into_iter()
        .map(|(a, b)| {
            let pair = BTreeSet::from([f.vertices[a], f.vertices[b]]);
            *mesh
                .edges
                .iter()
                .find(|(_, e)| BTreeSet::from(e.vertices) == pair)
                .unwrap()
                .0
        })
        .collect();
    (face, f.vertices.clone(), edges)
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
fn op(face: FaceId, edges: &[EdgeId], widths: &[(VertexId, f32)]) -> Operation {
    Operation::TaperedProfileBevel {
        edges: edges.to_vec(),
        reference_face: face,
        params: VariableProfileBevelParams {
            widths: widths
                .iter()
                .map(|&(vertex, width)| VertexBevelWidth { vertex, width })
                .collect(),
            profile: profile(),
        },
    }
}
fn closed(mesh: &PolyMesh) {
    validate(mesh).unwrap();
    let mut counts = BTreeMap::new();
    for f in mesh.faces.values() {
        assert_eq!(
            f.vertices.iter().collect::<BTreeSet<_>>().len(),
            f.vertices.len()
        );
        for (a, b) in f.boundary_corner_pairs().unwrap() {
            let mut pair = [f.vertices[a], f.vertices[b]];
            pair.sort();
            *counts.entry(pair).or_insert(0) += 1;
        }
    }
    assert!(counts.values().all(|n| *n == 2));
    assert_eq!(
        mesh.vertices.len() as isize - mesh.edges.len() as isize + mesh.faces.len() as isize,
        2
    );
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

#[test]
fn single_edge_fades_to_shared_tip_with_triangle_bands_and_exact_volume() {
    let source = cube();
    let (face, vertices, edges) = rim(&source);
    for zero in 0..2 {
        let widths = if zero == 0 { [0., 0.25] } else { [0.25, 0.] };
        let p = plan(
            &source,
            &op(
                face,
                &edges[..1],
                &[(vertices[0], widths[0]), (vertices[1], widths[1])],
            ),
        )
        .unwrap();
        let out = evaluate_reference(&p).unwrap();
        closed(&out);
        let tip = vertices[zero];
        assert_eq!(p.vertex_roles["tips"], vec![tip]);
        assert_eq!(out.vertices[&tip], source.vertices[&tip]);
        assert_eq!(
            out.vertices
                .values()
                .filter(|q| **q == source.vertices[&tip])
                .count(),
            1
        );
        assert_eq!(out.vertices.len(), 8 - 1 + profile().len());
        assert_eq!(p.output_roles["termination_faces"].len(), 1);
        assert_eq!(p.output_roles["bevel_faces"].len(), profile().len() - 1);
        for (band, samples) in profile().windows(2).enumerate() {
            let ids = &p.output_roles[&format!("profile_band_{band}")];
            assert_eq!(ids.len(), 1);
            let f = &out.faces[&ids[0]];
            assert_eq!(f.vertices.len(), 3);
            assert_eq!(f.quad_diagonal, None);
            assert!(f.vertices.contains(&tip));
            // Positive endpoint stations solve the two independent cube planes.
            let endpoint = source.vertices[&vertices[1 - zero]];
            let a = source.vertices[&vertices[0]];
            let b = source.vertices[&vertices[1]];
            let side_axis = (0..2).find(|&k| a[k] == b[k]).unwrap();
            for sample in samples {
                let mut expected = endpoint;
                expected[2] = 1. - 0.25 * sample[1];
                expected[side_axis] *= 1. - 0.25 * sample[0];
                assert!(f.vertices.iter().any(|v| out.vertices[v] == expected));
            }
        }
        // Integral of removed section area A*w(t)^2 along the length-2 edge.
        let area: f64 = profile()
            .windows(2)
            .map(|s| (s[0][0] as f64 + s[1][0] as f64) * (s[0][1] as f64 - s[1][1] as f64) / 2.)
            .sum();
        let expected = 8. - 2. * area * 0.25_f64.powi(2) / 3.;
        assert!((volume(&out) - expected).abs() < 1e-10);
    }
}

#[test]
fn two_and_three_edge_chains_have_two_tips_and_shared_positive_miters() {
    let source = cube();
    let (face, vertices, edges) = rim(&source);
    for count in [2, 3] {
        let widths = (0..=count)
            .map(|i| (vertices[i], if i == 0 || i == count { 0. } else { 0.125 }))
            .collect::<Vec<_>>();
        let operation = op(face, &edges[..count], &widths);
        let p = plan(&source, &operation).unwrap();
        let out = evaluate_reference(&p).unwrap();
        closed(&out);
        assert_eq!(
            p.vertex_roles["tips"]
                .iter()
                .copied()
                .collect::<BTreeSet<_>>(),
            BTreeSet::from([vertices[0], vertices[count]])
        );
        assert!(p.output_roles["termination_faces"].is_empty());
        for band in 0..profile().len() - 1 {
            let faces = &p.output_roles[&format!("profile_band_{band}")];
            assert_eq!(faces.len(), count);
            assert_eq!(
                faces
                    .iter()
                    .filter(|id| out.faces[id].vertices.len() == 3)
                    .count(),
                2
            );
            assert_eq!(
                faces
                    .iter()
                    .filter(|id| out.faces[id].vertices.len() == 4)
                    .count(),
                count - 2
            );
        }
        for &(v, width) in widths.iter().filter(|(_, w)| *w > 0.) {
            let q = source.vertices[&v];
            for [x, y] in profile() {
                let expected = [
                    q[0] * (1. - width * x),
                    q[1] * (1. - width * x),
                    1. - width * y,
                ];
                assert!(out.vertices.values().any(|p| *p == expected));
            }
        }
        let mut reordered = operation;
        if let Operation::TaperedProfileBevel { edges, params, .. } = &mut reordered {
            edges.reverse();
            params.widths.reverse();
        }
        assert_eq!(p, plan(&source, &reordered).unwrap());
    }
}

#[test]
fn affine_source_fields_and_triangle_generated_attributes_are_preserved() {
    let mut source = cube();
    let (face, vertices, edges) = rim(&source);
    for (&id, f) in &mut source.faces {
        f.material = id.0 as u32;
        f.shading = FaceShading::Smooth;
        f.corner_uvs = f
            .vertices
            .iter()
            .map(|v| {
                let q = source.vertices[v];
                [q[0] + q[2], q[1] - q[2]]
            })
            .collect();
        source.game_attributes.uv1.insert(id, f.corner_uvs.clone());
        source.game_attributes.colors.insert(
            id,
            f.vertices
                .iter()
                .map(|v| {
                    let q = source.vertices[v];
                    [0.5 + q[0] * 0.25, 0.5 + q[1] * 0.25, 0.5 + q[2] * 0.25, 1.]
                })
                .collect(),
        );
    }
    for e in source.edges.values_mut() {
        e.seam = true;
    }
    let p = plan(
        &source,
        &op(face, &edges[..1], &[(vertices[0], 0.), (vertices[1], 0.25)]),
    )
    .unwrap();
    let out = evaluate_reference(&p).unwrap();
    closed(&out);
    for id in &p.output_roles["modified_faces"] {
        let f = &out.faces[id];
        assert_eq!(f.material, source.faces[id].material);
        assert_eq!(f.shading, FaceShading::Smooth);
        assert_eq!(p.provenance[id], vec![*id]);
        for (i, v) in f.vertices.iter().enumerate() {
            let q = out.vertices[v];
            assert_eq!(f.corner_uvs[i], [q[0] + q[2], q[1] - q[2]]);
            assert_eq!(
                out.game_attributes.colors[id][i],
                [0.5 + q[0] * 0.25, 0.5 + q[1] * 0.25, 0.5 + q[2] * 0.25, 1.]
            );
        }
        assert_eq!(out.game_attributes.uv1[id], f.corner_uvs);
    }
    for id in &p.output_roles["bevel_faces"] {
        let f = &out.faces[id];
        assert_eq!(f.vertices.len(), 3);
        assert_eq!(f.material, source.faces[&face].material);
        assert_eq!(f.shading, FaceShading::Smooth);
        assert_eq!(out.game_attributes.uv1[id], f.corner_uvs);
        assert_eq!(
            out.game_attributes.colors[id],
            vec![[0.5, 0.5, 0.75, 1.]; 3]
        );
        assert_eq!(p.provenance[id].len(), 2);
    }
    assert!(out.edges.values().all(|e| e.seam));
}

#[test]
fn rejects_interior_zero_closed_all_zero_and_invalid_width_contracts() {
    let source = cube();
    let (face, vertices, edges) = rim(&source);
    let valid = op(
        face,
        &edges[..2],
        &[(vertices[0], 0.), (vertices[1], 0.125), (vertices[2], 0.)],
    );
    for case in 0..9 {
        let mut bad = valid.clone();
        if let Operation::TaperedProfileBevel { params, .. } = &mut bad {
            match case {
                0 => params.widths[1].width = 0.,
                1 => {
                    params.widths[0].width = 0.125;
                    params.widths[1].width = 0.;
                }
                2 => params.widths[1].width = -0.1,
                3 => params.widths[1].width = f32::NAN,
                4 => params.widths[1].width = f32::INFINITY,
                5 => {
                    params.widths.pop();
                }
                6 => params.widths.push(params.widths[0].clone()),
                7 => params.widths[1].vertex = VertexId(u64::MAX),
                _ => params.widths[1].width = 0.5,
            }
        }
        assert!(plan(&source, &bad).is_err(), "case {case}");
    }
    assert!(
        plan(
            &source,
            &op(
                face,
                &edges,
                &vertices.iter().map(|&v| (v, 0.125)).collect::<Vec<_>>()
            )
        )
        .unwrap_err()
        .to_string()
        .contains("open")
    );
    let mut legacy = valid;
    if let Operation::TaperedProfileBevel {
        edges,
        reference_face,
        params,
    } = legacy
    {
        legacy = Operation::VariableProfileBevel {
            edges,
            reference_face,
            params,
        };
    }
    assert!(
        plan(&source, &legacy)
            .unwrap_err()
            .to_string()
            .contains("zero-width")
    );
}

#[test]
fn precision_and_attribute_guards_remain_active_at_tips() {
    let source = cube();
    let (face, vertices, edges) = rim(&source);
    let operation = op(face, &edges[..1], &[(vertices[0], 0.), (vertices[1], 0.25)]);
    let mut shifted = source.clone();
    for q in shifted.vertices.values_mut() {
        q[0] += 8_388_608.;
    }
    assert!(
        plan(&shifted, &operation)
            .unwrap_err()
            .to_string()
            .contains("conditioning")
    );
    let mut gap = source.clone();
    gap.game_attributes
        .uv1
        .insert(face, gap.faces[&face].corner_uvs.clone());
    assert!(
        plan(&gap, &operation)
            .unwrap_err()
            .to_string()
            .contains("all-or-none")
    );
    let mut nonaffine = source.clone();
    nonaffine.faces.get_mut(&face).unwrap().corner_uvs[0][0] += 0.1;
    assert!(plan(&nonaffine, &operation).is_err());
    let mut tiny = operation;
    if let Operation::TaperedProfileBevel { params, .. } = &mut tiny {
        params.profile = vec![[0., 1.], [1e-9, 0.5], [1., 0.]];
    }
    assert!(
        plan(&source, &tiny)
            .unwrap_err()
            .to_string()
            .contains("smallest width-scaled")
    );
}

#[test]
fn positive_open_chain_matches_legacy_geometry() {
    let source = cube();
    let (face, vertices, edges) = rim(&source);
    let tapered = op(
        face,
        &edges[..1],
        &[(vertices[0], 0.125), (vertices[1], 0.25)],
    );
    let legacy = match tapered.clone() {
        Operation::TaperedProfileBevel {
            edges,
            reference_face,
            params,
        } => Operation::VariableProfileBevel {
            edges,
            reference_face,
            params,
        },
        _ => unreachable!(),
    };
    let p = plan(&source, &tapered).unwrap();
    assert!(p.vertex_roles["tips"].is_empty());
    let old = plan(&source, &legacy).unwrap();
    assert_eq!(
        evaluate_reference(&p).unwrap(),
        evaluate_reference(&old).unwrap()
    );
    assert_eq!(p.output_roles, old.output_roles);
}
