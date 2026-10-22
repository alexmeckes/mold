use mesh_model::*;
use std::collections::BTreeMap;
fn cube() -> PolyMesh {
    evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box { size: [8., 6., 4.] }),
        )
        .unwrap(),
    )
    .unwrap()
}
fn support(m: &PolyMesh) -> (FaceId, EdgeId) {
    let face = select_normal(m, [0., 0., 1.], 0.999).unwrap()[0];
    let edge = m
        .edges
        .iter()
        .find_map(|(&id, e)| {
            e.vertices
                .iter()
                .all(|v| m.vertices[v][1] == -3. && m.vertices[v][2] == 2.)
                .then_some(id)
        })
        .unwrap();
    (face, edge)
}
fn params() -> edge_flange::Params {
    edge_flange::Params {
        span: [1., 3.],
        reach: 2.,
        thickness: 1.,
    }
}
fn run(
    m: &PolyMesh,
    f: FaceId,
    e: EdgeId,
    p: edge_flange::Params,
) -> Result<OperationPlan, ModelError> {
    plan(
        m,
        &Operation::EdgeFlange {
            face: f,
            edge: e,
            params: p,
        },
    )
}
fn volume(m: &PolyMesh) -> f64 {
    let t = triangulate(m).unwrap();
    t.mesh
        .triangles
        .iter()
        .map(|tri| {
            let [a, b, c] = tri.map(|i| t.mesh.positions[i as usize].map(f64::from));
            (a[0] * (b[1] * c[2] - b[2] * c[1])
                + a[1] * (b[2] * c[0] - b[0] * c[2])
                + a[2] * (b[0] * c[1] - b[1] * c[0]))
                / 6.
        })
        .sum()
}
fn closed(m: &PolyMesh) {
    validate(m).unwrap();
    let mut edges = BTreeMap::new();
    for f in m.faces.values() {
        for (a, b) in f.boundary_corner_pairs().unwrap() {
            let (a, b) = (f.vertices[a], f.vertices[b]);
            let mut pair = [a, b];
            pair.sort();
            edges.entry(pair).or_insert(Vec::new()).push(a < b);
        }
    }
    assert!(edges.values().all(|v| v.len() == 2 && v[0] != v[1]));
}
#[test]
fn flange_extends_body_footprint_adds_exact_volume_and_shares_closed_topology() {
    let m = cube();
    let (f, e) = support(&m);
    let before = m.clone();
    let p = run(&m, f, e, params()).unwrap();
    let out = evaluate_reference(&p).unwrap();
    closed(&out);
    assert_eq!(m, before);
    assert_eq!(out.faces.len(), 11);
    assert_eq!(out.vertices.len(), 16);
    assert!((volume(&out) - 196.).abs() < 1e-7);
    assert_eq!(
        out.vertices
            .values()
            .map(|p| p[1])
            .fold(f32::INFINITY, f32::min),
        -5.
    );
    assert_eq!(p.output_roles["top"].len(), 1);
    assert_eq!(p.output_roles["walls"].len(), 3);
    assert_eq!(p.edge_roles["root"].len(), 1);
    assert_eq!(p.edge_roles["remaining"].len(), 2);
    let top = &out.faces[&p.output_roles["top"][0]];
    assert!(top.vertices.iter().all(|v| out.vertices[v][2] == 2.));
    for (&id, face) in &m.faces {
        if id != f && !p.output_roles["attachment"].contains(&id) {
            assert_eq!(&out.faces[&id], face);
        }
    }
    for (&id, edge) in &m.edges {
        if id != e {
            assert_eq!(&out.edges[&id], edge);
        }
    }
}
#[test]
fn repeated_tabs_use_remaining_edge_and_keep_independent_charts_and_source_attributes() {
    let mut m = cube();
    let (f, e) = support(&m);
    for (&id, face) in &m.faces {
        m.game_attributes.uv1.insert(
            id,
            face.corner_uvs
                .iter()
                .map(|v| [v[0] * 2., v[1] * 2.])
                .collect(),
        );
        m.game_attributes
            .colors
            .insert(id, vec![[0.2, 0.4, 0.6, 1.]; face.vertices.len()]);
    }
    m.faces.get_mut(&f).unwrap().material = 7;
    m.edges.get_mut(&e).unwrap().seam = true;
    m.edges.get_mut(&e).unwrap().crease = 0.75;
    let p = run(&m, f, e, params()).unwrap();
    let out = evaluate_reference(&p).unwrap();
    closed(&out);
    for id in p.output_roles["top"]
        .iter()
        .chain(&p.output_roles["bottom"])
        .chain(&p.output_roles["walls"])
    {
        assert_eq!(out.faces[id].material, 7);
        assert_eq!(out.game_attributes.uv1[id], out.faces[id].corner_uvs);
        assert_eq!(out.game_attributes.colors[id], vec![[0.2, 0.4, 0.6, 1.]; 4]);
        assert_eq!(p.provenance[id], vec![f]);
    }
    for id in &p.edge_roles["remaining"] {
        assert!(out.edges[id].seam);
        assert_eq!(out.edges[id].crease, 0.75);
    }
    for (&id, old) in &m.faces {
        let new = &out.faces[&id];
        for (i, v) in old.vertices.iter().enumerate() {
            let j = new.vertices.iter().position(|w| w == v).unwrap();
            assert_eq!(new.corner_uvs[j], old.corner_uvs[i]);
            assert_eq!(
                out.game_attributes.uv1[&id][j],
                m.game_attributes.uv1[&id][i]
            );
        }
    }
    let edge = p.edge_roles["remaining"]
        .iter()
        .copied()
        .find(|e| {
            let [a, b] = out.edges[e].vertices.map(|v| out.vertices[&v]);
            (a[0] - b[0]).abs() > 4.
        })
        .unwrap();
    let next = run(&out, f, edge, params()).unwrap();
    let twice = evaluate_reference(&next).unwrap();
    closed(&twice);
    assert!((volume(&twice) - 200.).abs() < 1e-6);
}
#[test]
fn rotated_edge_frames_preserve_span_reach_and_thickness() {
    let mut m = cube();
    let (f, e) = support(&m);
    for p in m.vertices.values_mut() {
        let [x, y, z] = *p;
        *p = [0.8 * x - 0.6 * y, 0.6 * x + 0.8 * y, z];
    }
    let p = run(&m, f, e, params()).unwrap();
    let out = evaluate_reference(&p).unwrap();
    closed(&out);
    assert!((volume(&out) - volume(&m) - 4.).abs() < 5e-6);
    let mut tilted = cube();
    let (f, e) = support(&tilted);
    for p in tilted.vertices.values_mut() {
        let [x, y, z] = *p;
        *p = [x, 0.8 * y - 0.6 * z, 0.6 * y + 0.8 * z];
    }
    let p = run(&tilted, f, e, params()).unwrap();
    let out = evaluate_reference(&p).unwrap();
    closed(&out);
    assert!((volume(&out) - volume(&tilted) - 4.).abs() < 7e-6);
}
#[test]
fn invalid_bounds_nonaffine_fields_and_precision_fail_without_input_mutation() {
    let m = cube();
    let (f, e) = support(&m);
    let before = m.clone();
    for p in [
        edge_flange::Params {
            span: [0., 2.],
            ..params()
        },
        edge_flange::Params {
            span: [2., 1.],
            ..params()
        },
        edge_flange::Params {
            span: [1., 8.],
            ..params()
        },
        edge_flange::Params {
            thickness: 4.,
            ..params()
        },
        edge_flange::Params {
            reach: f32::INFINITY,
            ..params()
        },
        edge_flange::Params {
            thickness: 0.,
            ..params()
        },
    ] {
        assert!(run(&m, f, e, p).is_err());
    }
    assert_eq!(m, before);
    let mut nonaffine = m.clone();
    nonaffine.faces.get_mut(&f).unwrap().corner_uvs[0][0] += 0.2;
    assert!(run(&nonaffine, f, e, params()).is_err());
    let mut far = m.clone();
    for p in far.vertices.values_mut() {
        p[0] += 1_000_000.;
    }
    assert!(
        run(
            &far,
            f,
            e,
            edge_flange::Params {
                span: [0.13, 0.37],
                reach: 0.23,
                thickness: 0.1
            }
        )
        .is_err()
    );
}
fn merge(mut a: PolyMesh, b: PolyMesh) -> PolyMesh {
    let offset = a.next_id;
    for (id, p) in b.vertices {
        a.vertices.insert(VertexId(id.0 + offset), p);
    }
    for (id, mut f) in b.faces {
        for v in &mut f.vertices {
            v.0 += offset;
        }
        a.faces.insert(FaceId(id.0 + offset), f);
    }
    for (id, mut e) in b.edges {
        for v in &mut e.vertices {
            v.0 += offset;
        }
        a.edges.insert(EdgeId(id.0 + offset), e);
    }
    a.next_id += b.next_id;
    a
}
#[test]
fn crossing_and_wholly_swallowed_remote_solids_and_inside_out_input_reject() {
    let source = cube();
    let (f, e) = support(&source);
    for y in [-4., -4.9] {
        let mut obstacle = cube();
        for p in obstacle.vertices.values_mut() {
            p[0] = p[0] / 16. - 2.;
            p[1] = p[1] / 12. + y;
            p[2] = p[2] / 8. + 1.5;
        }
        let m = merge(source.clone(), obstacle);
        closed(&m);
        let before = m.clone();
        assert!(run(&m, f, e, params()).is_err());
        assert_eq!(m, before);
    }
    let mut inward = source.clone();
    for face in inward.faces.values_mut() {
        face.vertices.reverse();
        face.corner_uvs.reverse();
    }
    assert!(run(&inward, f, e, params()).is_err());
}
#[test]
fn nonconstant_edited_fields_sample_their_own_charts_and_new_color_repeats_root() {
    let mut m = cube();
    let (face, edge) = support(&m);
    for (&id, f) in &m.faces {
        let positions = f.vertices.iter().map(|v| m.vertices[v]).collect::<Vec<_>>();
        m.game_attributes.uv1.insert(
            id,
            positions
                .iter()
                .map(|p| [10. + p[0] * 0.5 + p[2], 20. + p[1] * 0.25])
                .collect(),
        );
        m.game_attributes.colors.insert(
            id,
            positions
                .iter()
                .map(|p| [0.3 + p[0] * 0.01, 0.4 + p[1] * 0.01, 0.5 + p[2] * 0.01, 1.])
                .collect(),
        );
    }
    let plan = run(&m, face, edge, params()).unwrap();
    let out = evaluate_reference(&plan).unwrap();
    closed(&out);
    for id in [face, plan.output_roles["attachment"][0]] {
        for (i, v) in out.faces[&id].vertices.iter().enumerate() {
            let p = out.vertices[v];
            let uv = out.game_attributes.uv1[&id][i];
            assert!((uv[0] - (10. + p[0] * 0.5 + p[2])).abs() < 2e-6);
            assert!((uv[1] - (20. + p[1] * 0.25)).abs() < 2e-6);
            let expected = [0.3 + p[0] * 0.01, 0.4 + p[1] * 0.01, 0.5 + p[2] * 0.01, 1.];
            for (a, b) in out.game_attributes.colors[&id][i].iter().zip(expected) {
                assert!((a - b).abs() < 2e-7);
            }
        }
    }
    for id in plan.output_roles["top"]
        .iter()
        .chain(&plan.output_roles["bottom"])
        .chain(&plan.output_roles["walls"])
    {
        for (i, v) in out.faces[id].vertices.iter().enumerate() {
            let p = out.vertices[v];
            let color = out.game_attributes.colors[id][i];
            for (a, b) in color.iter().zip([0.3 + p[0] * 0.01, 0.37, 0.52, 1.]) {
                assert!((a - b).abs() < 2e-7);
            }
        }
    }
}
#[test]
fn peripheral_groove_island_vents_and_flange_mounting_hole_compose_with_expected_volume() {
    let m = cube();
    let (face, edge) = support(&m);
    let groove = plan(
        &m,
        &Operation::ClosedPathFeature {
            face,
            params: closed_path_feature::Params {
                anchor: [0., 0., 2.],
                tangent: [1., 0., 0.],
                path: vec![[-2., -1.5], [2., -1.5], [2., 1.5], [-2., 1.5]],
                width: 0.5,
                corner: closed_path_feature::CornerStyle::Miter,
                feature: path_feature::Feature::Groove { depth: 0.5 },
                name: "peripheral".into(),
            },
        },
    )
    .unwrap();
    let island = groove.output_roles["island"][0];
    let m = evaluate_reference(&groove).unwrap();
    closed(&m);
    let exit = select_normal(&m, [0., 0., -1.], 0.999).unwrap()[0];
    let vents = plan(
        &m,
        &Operation::FeaturePattern {
            face: island,
            params: feature_pattern::Params {
                feature: feature_pattern::Feature::Pocket {
                    params: profile_pocket::Params {
                        anchor: [-0.75, 0., 2.],
                        tangent: [1., 0., 0.],
                        profile: ProfileShape::Rectangle {
                            center: [0.; 2],
                            size: [0.5; 2],
                        },
                        termination: profile_pocket::Termination::Through { exit_face: exit },
                        name: "vent".into(),
                    },
                },
                placement: feature_pattern::Placement::Linear {
                    step: [1.5, 0.],
                    count: 2,
                },
            },
        },
    )
    .unwrap();
    let m = evaluate_reference(&vents).unwrap();
    closed(&m);
    let flange = run(&m, face, edge, params()).unwrap();
    let m = evaluate_reference(&flange).unwrap();
    closed(&m);
    assert!((volume(&m) - 190.5).abs() < 1e-5);
    let mounting_hole = plan(
        &m,
        &Operation::ProfilePocket {
            face: flange.output_roles["top"][0],
            params: profile_pocket::Params {
                anchor: [-2., -4., 2.],
                tangent: [1., 0., 0.],
                profile: ProfileShape::Rectangle {
                    center: [0.; 2],
                    size: [0.5; 2],
                },
                termination: profile_pocket::Termination::Through {
                    exit_face: flange.output_roles["bottom"][0],
                },
                name: "mount".into(),
            },
        },
    )
    .unwrap();
    let m = evaluate_reference(&mounting_hole).unwrap();
    closed(&m);
    assert!((volume(&m) - 190.25).abs() < 1e-5);
}

#[test]
fn almost_orthogonal_sheared_side_rejects_dimension_relative_attachment_slivers() {
    let mut m = cube();
    let (face, edge) = support(&m);
    for p in m.vertices.values_mut() {
        p[1] += 2e-5 * (2. - p[2]);
    }
    validate(&m).unwrap();
    let before = m.clone();
    let error = run(&m, face, edge, params()).unwrap_err();
    assert!(error.to_string().contains("orthogonality"), "{error}");
    assert_eq!(m, before);
}
