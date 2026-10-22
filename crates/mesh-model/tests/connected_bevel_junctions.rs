use mesh_model::*;
use std::collections::{BTreeMap, BTreeSet};

fn apply(source: &PolyMesh, operation: Operation) -> PolyMesh {
    evaluate_reference(&plan(source, &operation).unwrap()).unwrap()
}
fn cube() -> PolyMesh {
    apply(
        &PolyMesh::default(),
        Operation::Primitive(Primitive::Box { size: [4., 3., 2.] }),
    )
}
fn reentrant_prism() -> PolyMesh {
    let flat = apply(
        &PolyMesh::default(),
        Operation::Primitive(Primitive::Profile {
            profile: Profile {
                outer: ProfileShape::Polygon {
                    points: vec![[0., 0.], [3., 0.], [3., 1.], [1., 1.], [1., 3.], [0., 3.]],
                },
                holes: vec![],
            },
        }),
    );
    apply(
        &flat,
        Operation::ExtrudeProfile {
            face: *flat.faces.keys().next().unwrap(),
            height: 6.,
        },
    )
}
fn incident(source: &PolyMesh, point: [f32; 3]) -> Vec<EdgeId> {
    let vertex = *source
        .vertices
        .iter()
        .find(|(_, p)| **p == point)
        .unwrap()
        .0;
    source
        .edges
        .iter()
        .filter(|(_, e)| e.vertices.contains(&vertex))
        .map(|(&id, _)| id)
        .collect()
}
fn run(source: &PolyMesh, edges: Vec<EdgeId>, width: f32) -> OperationPlan {
    plan(source, &Operation::ConnectedBevel { edges, width }).unwrap()
}
fn volume(mesh: &PolyMesh) -> f64 {
    let triangles = triangulate(mesh).unwrap();
    triangles
        .mesh
        .triangles
        .iter()
        .map(|triangle| {
            let [a, b, c] = triangle.map(|i| triangles.mesh.positions[i as usize].map(f64::from));
            (a[0] * (b[1] * c[2] - b[2] * c[1])
                + a[1] * (b[2] * c[0] - b[0] * c[2])
                + a[2] * (b[0] * c[1] - b[1] * c[0]))
                / 6.
        })
        .sum()
}
fn oriented_closed(mesh: &PolyMesh) {
    let mut incidence = BTreeMap::<[VertexId; 2], Vec<bool>>::new();
    for face in mesh.faces.values() {
        for (i, j) in face.boundary_corner_pairs().unwrap() {
            let mut pair = [face.vertices[i], face.vertices[j]];
            let forward = pair[0] < pair[1];
            pair.sort();
            incidence.entry(pair).or_default().push(forward);
        }
    }
    assert!(incidence.values().all(|v| v.len() == 2 && v[0] != v[1]));
    assert!(volume(mesh) > 0.);
    validate(mesh).unwrap();
}
fn length(source: &PolyMesh, edge: EdgeId) -> f64 {
    let [a, b] = source.edges[&edge].vertices.map(|v| source.vertices[&v]);
    (0..3)
        .map(|k| (f64::from(a[k]) - f64::from(b[k])).powi(2))
        .sum::<f64>()
        .sqrt()
}

#[test]
fn convex_single_two_and_three_way_junctions_keep_analytic_chamfer_volume() {
    let source = cube();
    let edges = incident(&source, [-2., -1.5, -1.]);
    let w = 0.125f32;
    for count in [1, 2, 3] {
        let selected = edges[..count].to_vec();
        let p = run(&source, selected.clone(), w);
        let result = evaluate_reference(&p).unwrap();
        oriented_closed(&result);
        let width = f64::from(w);
        // Sum of triangular edge wedges, corrected for their shared corner.
        let expected = 24.
            - 0.5 * width.powi(2) * selected.iter().map(|&e| length(&source, e)).sum::<f64>()
            + (count - 1) as f64 * width.powi(3) / 3.;
        assert!(
            (volume(&result) - expected).abs() < 2e-6,
            "{count}: {} != {expected}",
            volume(&result)
        );
        assert_eq!(p.output_roles["junction_faces"].is_empty(), count == 1);
        assert_eq!(
            p.output_roles["termination_faces"].len(),
            if count == 1 { 2 } else { count }
        );
        let mut reversed = selected;
        reversed.reverse();
        assert_eq!(p, run(&source, reversed, w));
    }
}

#[test]
fn isolated_concave_edge_has_exact_fill_volume_and_clean_partial_terminations() {
    let source = reentrant_prism();
    assert!((volume(&source) - 30.).abs() < 1e-9);
    let edge = *incident(&source, [1., 1., 6.])
        .iter()
        .find(|&&e| length(&source, e) == 6.)
        .unwrap();
    let p = run(&source, vec![edge], 0.125);
    let result = evaluate_reference(&p).unwrap();
    oriented_closed(&result);
    assert!((volume(&result) - (30. + 0.5 * 0.125f64.powi(2) * 6.)).abs() < 2e-6);
    assert_eq!(p.output_roles["termination_faces"].len(), 2);
    assert!(p.output_roles["junction_faces"].is_empty());
    // The two rectangular-prism cap planes remain exact at each termination.
    for id in &p.output_roles["termination_faces"] {
        let f = &result.faces[id];
        let z = result.vertices[&f.vertices[0]][2];
        assert!(z == 0. || z == 6.);
        assert!(f.vertices.iter().all(|v| result.vertices[v][2] == z));
    }
}

#[test]
fn mixed_convex_concave_two_and_three_way_chains_have_exact_slice_integral_volumes() {
    let source = reentrant_prism();
    let all = incident(&source, [1., 1., 6.]);
    let vertical = *all.iter().find(|&&e| length(&source, e) == 6.).unwrap();
    let horizontal = all
        .iter()
        .copied()
        .filter(|e| *e != vertical)
        .collect::<Vec<_>>();
    let width = 0.125f32;
    for count in [2, 3] {
        let mut edges = vec![vertical];
        edges.extend(&horizontal[..count - 1]);
        let p = run(&source, edges.clone(), width);
        let result = evaluate_reference(&p).unwrap();
        oriented_closed(&result);
        assert!(!p.output_roles["junction_faces"].is_empty());
        assert_eq!(p.output_roles["termination_faces"].len(), count);
        let w = f64::from(width);
        let signed_length = 6.
            - edges
                .iter()
                .filter(|&&e| e != vertical)
                .map(|&e| length(&source, e))
                .sum::<f64>();
        let leading_wedge_volume = 0.5 * w * w * signed_length;
        let delta = volume(&result) - 30.;
        // Independent horizontal-slice integration at depth t in [0,w]:
        // degree3 removes 4(w-t)+(w-t)^2 and fills t^2/2; below w the
        // vertical concave strip fills w^2/2. Degree2's central triangle
        // lies in u=t and its local added/removed cubic terms cancel.
        let expected_delta =
            leading_wedge_volume - if count == 3 { 2. * w.powi(3) / 3. } else { 0. };
        assert!(
            (delta - expected_delta).abs() <= 2e-6,
            "{count}: delta {delta}, exact integral {expected_delta}"
        );
        assert!(delta > 0.);
        let common = [1., 1., 6.];
        let junction_vertices = p.output_roles["junction_faces"]
            .iter()
            .flat_map(|f| result.faces[f].vertices.iter())
            .collect::<BTreeSet<_>>();
        for vertex in junction_vertices {
            assert!(
                (0..3).all(|k| (result.vertices[vertex][k] - common[k]).abs() <= 2. * width + 1e-6)
            );
        }
    }
}

#[test]
fn varying_retained_channels_and_remote_policies_survive_mixed_junctions() {
    let mut source = reentrant_prism();
    for (&id, face) in &mut source.faces {
        face.material = id.0 as u32 % 11;
        face.corner_uvs = face
            .vertices
            .iter()
            .map(|v| {
                let [x, y, z] = source.vertices[v];
                [id.0 as f32 + x + 2. * z, y - z]
            })
            .collect();
        source.game_attributes.uv1.insert(
            id,
            face.vertices
                .iter()
                .map(|v| {
                    let [x, y, z] = source.vertices[v];
                    [2. * x + y, 3. * z - y]
                })
                .collect(),
        );
        source.game_attributes.colors.insert(
            id,
            face.vertices
                .iter()
                .map(|v| {
                    let [x, y, z] = source.vertices[v];
                    [0.2 + 0.01 * x, 0.3 + 0.01 * y, 0.4 + 0.01 * z, 1.]
                })
                .collect(),
        );
    }
    let edges = incident(&source, [1., 1., 6.]);
    let remote = *source
        .edges
        .iter()
        .find(|(_, e)| {
            e.vertices
                .iter()
                .all(|v| source.vertices[v][0] == 0. && source.vertices[v][1] == 0.)
        })
        .unwrap()
        .0;
    source.edges.get_mut(&remote).unwrap().crease = 0.7;
    let p = run(&source, edges, 0.125);
    let result = evaluate_reference(&p).unwrap();
    oriented_closed(&result);
    assert_eq!(result.edges[&remote], source.edges[&remote]);
    for (&id, face) in &result.faces {
        assert!(
            p.provenance[&id]
                .iter()
                .all(|f| source.faces.contains_key(f))
        );
        for (i, &v) in face.vertices.iter().enumerate() {
            let [x, y, z] = result.vertices[&v];
            let color = result.game_attributes.colors[&id][i];
            assert_eq!(color[3], 1., "opaque source alpha must remain exact");
            assert!(
                color
                    .iter()
                    .all(|c| c.is_finite() && (0. ..=1.).contains(c))
            );
            if source.faces.contains_key(&id) {
                for (a, b) in face.corner_uvs[i]
                    .into_iter()
                    .zip([id.0 as f32 + x + 2. * z, y - z])
                {
                    assert!((a - b).abs() < 2e-5);
                }
                for (a, b) in result.game_attributes.uv1[&id][i]
                    .into_iter()
                    .zip([2. * x + y, 3. * z - y])
                {
                    assert!((a - b).abs() < 2e-5);
                }
                for (a, b) in
                    color
                        .into_iter()
                        .zip([0.2 + 0.01 * x, 0.3 + 0.01 * y, 0.4 + 0.01 * z, 1.])
                {
                    assert!((a - b).abs() < 2e-6);
                }
            } else {
                assert_eq!(result.game_attributes.uv1[&id], face.corner_uvs);
                assert_eq!(face.material, source.faces[&p.provenance[&id][0]].material);
            }
        }
    }
}

#[test]
fn shortened_source_seam_has_an_explicit_descendant() {
    let mut source = cube();
    let edges = incident(&source, [-2., -1.5, -1.]);
    let protected = edges[1];
    source.edges.get_mut(&protected).unwrap().seam = true;
    let [a, b] = source.edges[&protected]
        .vertices
        .map(|v| source.vertices[&v]);
    let axis = (0..3).find(|&k| a[k] != b[k]).unwrap();
    let result = evaluate_reference(&run(&source, vec![edges[0]], 0.125)).unwrap();
    let descendant = result
        .edges
        .values()
        .find(|e| {
            e.vertices
                .iter()
                .all(|v| (0..3).all(|k| k == axis || result.vertices[v][k] == a[k]))
        })
        .unwrap();
    assert!(descendant.seam);
    let [c, d] = descendant.vertices.map(|v| result.vertices[&v]);
    assert!(((c[axis] - d[axis]).abs() - ((a[axis] - b[axis]).abs() - 0.125)).abs() < 1e-6);
    oriented_closed(&result);
}

#[test]
fn incompatible_channels_and_out_of_range_signed_color_extrapolation_reject_atomically() {
    let source = reentrant_prism();
    let edges = incident(&source, [1., 1., 6.]);
    let operation = Operation::ConnectedBevel {
        edges,
        width: 0.125,
    };
    let corner = *source
        .vertices
        .iter()
        .find(|(_, p)| **p == [1., 1., 6.])
        .unwrap()
        .0;
    let cap = *source
        .faces
        .iter()
        .find(|(_, f)| {
            f.vertices.contains(&corner) && f.vertices.iter().all(|v| source.vertices[v][2] == 6.)
        })
        .unwrap()
        .0;
    let mut missing = source.clone();
    missing
        .game_attributes
        .uv1
        .insert(cap, vec![[0.; 2]; missing.faces[&cap].vertices.len()]);
    let before = missing.clone();
    assert!(plan(&missing, &operation).is_err());
    assert_eq!(before, missing);

    let mut colors = source;
    for (&id, face) in &colors.faces {
        colors
            .game_attributes
            .colors
            .insert(id, vec![[0.5, 0.5, 0.5, 1.]; face.vertices.len()]);
    }
    let face = &colors.faces[&cap];
    let i = face.vertices.iter().position(|v| *v == corner).unwrap();
    let n = face.vertices.len();
    let values = colors.game_attributes.colors.get_mut(&cap).unwrap();
    values[i][0] = 0.;
    values[(i + n - 1) % n][0] = 1.;
    values[(i + 1) % n][0] = 1.;
    validate(&colors).unwrap();
    let before = colors.clone();
    assert!(plan(&colors, &operation).is_err());
    assert_eq!(before, colors);
}
