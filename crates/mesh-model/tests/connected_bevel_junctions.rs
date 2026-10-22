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
fn mixed_convex_concave_two_and_three_way_chains_have_bounded_local_volume_corrections() {
    let source = reentrant_prism();
    let all = incident(&source, [1., 1., 6.]);
    let vertical = *all.iter().find(|&&e| length(&source, e) == 6.).unwrap();
    let horizontal = all
        .iter()
        .copied()
        .filter(|e| *e != vertical)
        .collect::<Vec<_>>();
    let width = 0.025f32;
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
        // The joined corner lies in a 2w cube. Away from that cube the
        // added concave and removed convex triangular prisms are exact.
        assert!(
            (delta - leading_wedge_volume).abs() <= 8. * w.powi(3) + 2e-6,
            "{count}: delta {delta}, wedge {leading_wedge_volume}"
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
