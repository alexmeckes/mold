use mesh_model::variable_profile_bevel::{VariableProfileBevelParams, VertexBevelWidth};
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
            let mut pair = [f.vertices[a], f.vertices[b]];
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
    (face, edges)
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
fn operation(source: &PolyMesh, edges: &[EdgeId], reference_face: FaceId) -> Operation {
    let vertices = edges
        .iter()
        .flat_map(|id| source.edges[id].vertices)
        .collect::<std::collections::BTreeSet<_>>();
    Operation::VariableProfileBevel {
        edges: edges.to_vec(),
        reference_face,
        params: VariableProfileBevelParams {
            widths: vertices
                .into_iter()
                .map(|vertex| VertexBevelWidth {
                    vertex,
                    width: if source.vertices[&vertex][0] == -1. {
                        0.125
                    } else {
                        0.25
                    },
                })
                .collect(),
            profile: profile(),
        },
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

#[test]
fn taper_single_edge_independent_cross_section_volume_and_width_interpolation() {
    let source = cube();
    let (face, edges) = rim(&source);
    let edge = *edges
        .iter()
        .find(|id| {
            let e = &source.edges[id];
            source.vertices[&e.vertices[0]][0] != source.vertices[&e.vertices[1]][0]
        })
        .unwrap();
    let p = plan(&source, &operation(&source, &[edge], face)).unwrap();
    let out = evaluate_reference(&p).unwrap();
    closed(&out);
    // Analytic section area is A*w(x)^2, with w linear from 1/8 to 1/4.
    // A = integral x dy over the authored cross section, independently of
    // the operation's vertices, triangulation, or offset solver.
    let area: f64 = profile()
        .windows(2)
        .map(|s| (s[0][0] as f64 + s[1][0] as f64) * (s[0][1] as f64 - s[1][1] as f64) / 2.)
        .sum();
    let (a, b) = (0.125_f64, 0.25_f64);
    let expected = 8. - 2. * area * (a * a + a * b + b * b) / 3.;
    assert!((volume(&out) - expected).abs() < 1e-10);
    assert_eq!(p.output_roles["termination_faces"].len(), 2);
    for (band, samples) in profile().windows(2).enumerate() {
        let f = &out.faces[&p.output_roles[&format!("profile_band_{band}")][0]];
        assert_eq!(f.vertices.len(), 4);
        assert_eq!(f.quad_diagonal, Some(QuadDiagonal::ZeroTwo));
        for (j, &v) in f.vertices.iter().enumerate() {
            let q = out.vertices[&v];
            let width = if q[0] == -1. { a } else { b };
            let s = samples[usize::from(j >= 2)];
            assert!((1. - q[2] as f64 - width * s[1] as f64).abs() < 1e-12);
            let side_axis = if source.vertices[&source.edges[&edge].vertices[0]][1] > 0. {
                1.
            } else {
                -1.
            };
            assert!((1. - side_axis * q[1] as f64 - width * s[0] as f64).abs() < 1e-12);
        }
        // Midpoints on each profile station interpolate the physical width.
        for station in [[0, 1], [3, 2]] {
            let qa = out.vertices[&f.vertices[station[0]]];
            let qb = out.vertices[&f.vertices[station[1]]];
            let s = samples[usize::from(station[0] == 3)];
            assert!(
                (1. - (qa[2] as f64 + qb[2] as f64) / 2. - (a + b) / 2. * s[1] as f64).abs()
                    < 1e-12
            );
        }
    }
}

#[test]
fn closed_rim_keeps_exact_corner_sections_warped_quads_and_order_invariance() {
    let source = cube();
    let (face, edges) = rim(&source);
    let op = operation(&source, &edges, face);
    let p = plan(&source, &op).unwrap();
    let out = evaluate_reference(&p).unwrap();
    closed(&out);
    assert!(p.output_roles["termination_faces"].is_empty());
    assert_eq!(p.output_roles["bevel_faces"].len(), 20);
    let mut warped = 0;
    for id in &p.output_roles["bevel_faces"] {
        let f = &out.faces[id];
        assert_eq!(f.vertices.len(), 4);
        assert_eq!(f.quad_diagonal, Some(QuadDiagonal::ZeroTwo));
        let q = f
            .vertices
            .iter()
            .map(|v| out.vertices[v].map(f64::from))
            .collect::<Vec<_>>();
        let d = |a: usize, b: usize| std::array::from_fn::<_, 3, _>(|k| q[a][k] - q[b][k]);
        let (a, b, c) = (d(1, 0), d(2, 0), d(3, 0));
        let det = a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0])
            + a[2] * (b[0] * c[1] - b[1] * c[0]);
        warped += usize::from(det.abs() > 1e-10);
    }
    assert!(
        warped > 0,
        "fixture must exercise nonplanar variable-width bands"
    );
    for &v in &source.faces[&face].vertices {
        let q = source.vertices[&v];
        let w = if q[0] < 0. { 0.125 } else { 0.25 };
        for s in profile() {
            let expected = [
                q[0] * (1. - w * s[0]),
                q[1] * (1. - w * s[0]),
                1. - w * s[1],
            ];
            assert!(
                out.vertices.values().any(|q| *q == expected),
                "missing {expected:?}"
            );
        }
    }
    let mut reverse = op.clone();
    if let Operation::VariableProfileBevel { edges, params, .. } = &mut reverse {
        edges.reverse();
        params.widths.reverse();
    }
    assert_eq!(p, plan(&source, &reverse).unwrap());
}

#[test]
fn retained_fields_generated_chart_policy_and_provenance() {
    let mut source = cube();
    let (face, edges) = rim(&source);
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
        source
            .game_attributes
            .colors
            .insert(id, vec![[0.25, 0.5, 0.75, 1.]; f.vertices.len()]);
    }
    for e in source.edges.values_mut() {
        e.seam = true;
    }
    let p = plan(&source, &operation(&source, &edges[..2], face)).unwrap();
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
        }
        assert_eq!(out.game_attributes.uv1[id], f.corner_uvs);
    }
    for id in &p.output_roles["bevel_faces"] {
        assert_eq!(p.provenance[id].len(), 2);
        assert_eq!(out.faces[id].material, source.faces[&face].material);
        assert_eq!(out.game_attributes.uv1[id], out.faces[id].corner_uvs);
        assert_eq!(
            out.game_attributes.colors[id],
            vec![[0.25, 0.5, 0.75, 1.]; 4]
        );
    }
    assert!(out.edges.values().all(|e| e.seam));
    let mut nonaffine = source.clone();
    nonaffine.faces.get_mut(&face).unwrap().corner_uvs[0][0] += 0.1;
    assert!(plan(&nonaffine, &operation(&nonaffine, &edges, face)).is_err());
}

#[test]
fn invalid_width_coverage_zero_nonfinite_budget_and_consuming_widths_reject() {
    let source = cube();
    let (face, edges) = rim(&source);
    let op = operation(&source, &edges, face);
    for case in 0..7 {
        let mut bad = op.clone();
        if let Operation::VariableProfileBevel { params, .. } = &mut bad {
            match case {
                0 => params.widths[0].width = 0.,
                1 => params.widths[0].width = f32::NAN,
                2 => {
                    params.widths.pop();
                }
                3 => params.widths.push(params.widths[0].clone()),
                4 => params.widths[0].vertex = VertexId(u64::MAX),
                5 => params.widths[0].width = 0.5,
                _ => params.widths = vec![params.widths[0].clone(); 129],
            }
        }
        let err = plan(&source, &bad).unwrap_err();
        if case == 0 {
            assert!(err.to_string().contains("zero-width"), "{err}");
        }
    }
    let mut invalid_source = source.clone();
    invalid_source.faces.get_mut(&face).unwrap().vertices = vec![VertexId(1); 32769];
    assert!(
        plan(&invalid_source, &op)
            .unwrap_err()
            .to_string()
            .contains("source budget")
    );
    let mut shifted = source.clone();
    for q in shifted.vertices.values_mut() {
        q[0] += 1_048_576.;
    }
    assert!(plan(&shifted, &op).is_err());
}

#[test]
fn angled_variable_rim_matches_independent_signed_plane_offsets() {
    let mut source = cube();
    let (face, edges) = rim(&source);
    for q in source.vertices.values_mut() {
        let [x, y, z] = *q;
        *q = [x + 0.5 * z, y + 0.25 * z, z];
    }
    validate(&source).unwrap();
    let widths = source.faces[&face]
        .vertices
        .iter()
        .map(|&vertex| VertexBevelWidth {
            vertex,
            width: if source.vertices[&vertex][0] < 0. {
                0.125
            } else {
                0.25
            },
        })
        .collect();
    let op = Operation::VariableProfileBevel {
        edges,
        reference_face: face,
        params: VariableProfileBevelParams {
            widths,
            profile: profile(),
        },
    };
    let p = plan(&source, &op).unwrap();
    let out = evaluate_reference(&p).unwrap();
    closed(&out);
    // Analytic source planes are x-z/2=+/-1, y-z/4=+/-1, z=1.
    // Solve those equations independently of the planner's plane normals.
    for &v in &source.faces[&face].vertices {
        let q = source.vertices[&v];
        let sx = (q[0] - 0.5).signum() as f64;
        let sy = (q[1] - 0.25).signum() as f64;
        let w = if sx < 0. { 0.125 } else { 0.25 };
        for [x, y] in profile() {
            let z = 1. - w * y as f64;
            let expected = [
                sx + 0.5 * z - sx * 1.25_f64.sqrt() * w * x as f64,
                sy + 0.25 * z - sy * 1.0625_f64.sqrt() * w * x as f64,
                z,
            ];
            assert!(
                out.vertices
                    .values()
                    .any(|q| (0..3).all(|k| (q[k] as f64 - expected[k]).abs() < 1e-7)),
                "missing angled sample {expected:?}"
            );
        }
    }
}

#[test]
fn constant_width_matches_angled_geometry_and_optional_channel_gaps_reject() {
    let source = cube();
    let (face, edges) = rim(&source);
    let mut op = operation(&source, &edges, face);
    if let Operation::VariableProfileBevel { params, .. } = &mut op {
        for width in &mut params.widths {
            width.width = 0.125;
        }
    }
    let variable = evaluate_reference(&plan(&source, &op).unwrap()).unwrap();
    let angled = evaluate_reference(
        &plan(
            &source,
            &Operation::AngledProfileBevel {
                edges: edges.clone(),
                reference_face: face,
                width: 0.125,
                profile: profile(),
            },
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(variable.vertices, angled.vertices);
    assert!((volume(&variable) - volume(&angled)).abs() < 1e-12);
    let mut gap = source.clone();
    gap.game_attributes
        .uv1
        .insert(face, gap.faces[&face].corner_uvs.clone());
    assert!(
        plan(&gap, &op)
            .unwrap_err()
            .to_string()
            .contains("all-or-none")
    );
    let mut tiny = op;
    if let Operation::VariableProfileBevel { params, .. } = &mut tiny {
        params.widths[0].width = 1e-9;
    }
    assert!(
        plan(&source, &tiny)
            .unwrap_err()
            .to_string()
            .contains("smallest width-scaled profile feature")
    );
}
