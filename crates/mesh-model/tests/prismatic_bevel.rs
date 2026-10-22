use mesh_model::*;
use std::collections::{BTreeMap, BTreeSet};
fn housing() -> PolyMesh {
    let profile = Profile {
        outer: ProfileShape::Rectangle {
            center: [0.; 2],
            size: [8., 6.],
        },
        holes: vec![ProfileHole {
            name: "opening".into(),
            shape: ProfileShape::Rectangle {
                center: [0.; 2],
                size: [4., 2.],
            },
        }],
    };
    let flat = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Profile { profile }),
        )
        .unwrap(),
    )
    .unwrap();
    evaluate_reference(
        &plan(
            &flat,
            &Operation::ExtrudeProfile {
                face: *flat.faces.keys().next().unwrap(),
                height: 3.,
            },
        )
        .unwrap(),
    )
    .unwrap()
}
fn edge_at(m: &PolyMesh, x: f32, y: f32) -> EdgeId {
    *m.edges
        .iter()
        .find(|(_, e)| {
            e.vertices
                .iter()
                .all(|v| m.vertices[v][0] == x && m.vertices[v][1] == y)
        })
        .unwrap()
        .0
}
fn run(m: &PolyMesh, edges: Vec<EdgeId>, width: f32, segments: u32) -> OperationPlan {
    plan(
        m,
        &Operation::PrismaticBevel {
            edges,
            width,
            segments,
            attribute_policy: Default::default(),
        },
    )
    .unwrap()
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
    let mut counts = BTreeMap::new();
    for f in m.faces.values() {
        for (i, j) in f.boundary_corner_pairs().unwrap() {
            let mut p = [f.vertices[i], f.vertices[j]];
            p.sort();
            *counts.entry(p).or_insert(0) += 1;
        }
    }
    assert!(counts.values().all(|n| *n == 2));
    validate(m).unwrap();
}
#[test]
fn concave_bore_and_convex_outer_corner_have_correct_radius_and_signed_volume() {
    let m = housing();
    for (x, y, sign) in [(2., 1., 1.), (4., 3., -1.)] {
        for segments in [1, 2, 4, 8, 16] {
            let p = run(&m, vec![edge_at(&m, x, y)], 0.25, segments);
            let out = evaluate_reference(&p).unwrap();
            closed(&out);
            let delta = 3.
                * 0.25f64.powi(2)
                * (1.
                    - 0.5
                        * segments as f64
                        * (std::f64::consts::FRAC_PI_2 / segments as f64).sin());
            assert!((volume(&out) - volume(&m) - sign * delta).abs() < 2e-5);
            let center = [x - 0.25, y - 0.25];
            let generated = p.output_roles["bevel_faces"]
                .iter()
                .flat_map(|id| out.faces[id].vertices.iter())
                .collect::<BTreeSet<_>>();
            for v in generated {
                let q = out.vertices[v];
                let r = ((q[0] - center[0]).powi(2) + (q[1] - center[1]).powi(2)).sqrt();
                assert!((r - 0.25).abs() < 2e-6, "{q:?} radius {r}");
            }
            assert_eq!(p.output_roles["bevel_faces"].len(), segments as usize);
            for f in out.faces.values().filter(|f| !f.hole_names.is_empty()) {
                assert_eq!(f.hole_names, ["opening"]);
            }
        }
    }
}
#[test]
fn several_bore_corners_preserve_remote_faces_policies_and_attribute_stencils() {
    let mut m = housing();
    for (&id, f) in &mut m.faces {
        f.shading = FaceShading::Smooth;
        f.material = (id.0 % 13) as u32;
        f.corner_uvs = f
            .vertices
            .iter()
            .map(|v| [m.vertices[v][0], m.vertices[v][1] + m.vertices[v][2]])
            .collect();
        // Nonconstant cap channels exercise source-face affine interpolation.
        let values = if f.hole_names.is_empty() {
            vec![[0.2, 0.7]; f.vertices.len()]
        } else {
            f.vertices
                .iter()
                .map(|v| [m.vertices[v][0], m.vertices[v][1]])
                .collect()
        };
        m.game_attributes.uv1.insert(id, values);
        m.game_attributes
            .colors
            .insert(id, vec![[0.3, 0.5, 0.7, 1.]; f.vertices.len()]);
    }
    let remote = edge_at(&m, -4., -3.);
    m.edges.get_mut(&remote).unwrap().crease = 0.8;
    let edges = vec![
        edge_at(&m, -2., -1.),
        edge_at(&m, 2., -1.),
        edge_at(&m, 2., 1.),
        edge_at(&m, -2., 1.),
    ];
    let p = run(&m, edges.clone(), 0.2, 4);
    let out = evaluate_reference(&p).unwrap();
    closed(&out);
    assert_eq!(out.edges[&remote], m.edges[&remote]);
    assert_eq!(p.output_roles["bevel_faces"].len(), 16);
    for (&id, f) in &out.faces {
        assert_eq!(f.shading, FaceShading::Smooth);
        assert_eq!(
            out.game_attributes.colors[&id],
            vec![[0.3, 0.5, 0.7, 1.]; f.vertices.len()]
        );
        if !p.output_roles["faces"].contains(&id) {
            assert_eq!(*f, m.faces[&id]);
        }
        if !f.hole_names.is_empty() {
            for (&v, uv) in f.vertices.iter().zip(&out.game_attributes.uv1[&id]) {
                assert!((uv[0] - out.vertices[&v][0]).abs() < 2e-6);
                assert!((uv[1] - out.vertices[&v][1]).abs() < 2e-6);
            }
        }
        assert!(p.provenance[&id].iter().all(|id| m.faces.contains_key(id)));
        if p.output_roles["bevel_faces"].contains(&id) {
            assert_eq!(f.material, m.faces[&p.provenance[&id][0]].material);
        }
    }
    assert!(out.edges.values().any(|e| e.seam));
    let mut reversed = edges;
    reversed.reverse();
    assert_eq!(p, run(&m, reversed, 0.2, 4));
}
#[test]
fn overlapping_or_protected_or_junction_edits_reject_atomically() {
    let m = housing();
    let e = edge_at(&m, 2., 1.);
    let junction = *m
        .edges
        .iter()
        .find(|(id, other)| **id != e && other.vertices.contains(&m.edges[&e].vertices[0]))
        .unwrap()
        .0;
    for op in [
        Operation::PrismaticBevel {
            edges: vec![e, e],
            width: 0.1,
            segments: 4,
            attribute_policy: Default::default(),
        },
        Operation::PrismaticBevel {
            edges: vec![e, junction],
            width: 0.1,
            segments: 4,
            attribute_policy: Default::default(),
        },
        Operation::PrismaticBevel {
            edges: vec![e, edge_at(&m, 2., -1.)],
            width: 0.8,
            segments: 4,
            attribute_policy: Default::default(),
        },
        Operation::PrismaticBevel {
            edges: vec![e],
            width: 0.1,
            segments: 0,
            attribute_policy: Default::default(),
        },
    ] {
        let before = m.clone();
        assert!(plan(&m, &op).is_err());
        assert_eq!(before, m);
    }
    let mut protected = m.clone();
    protected.edges.get_mut(&e).unwrap().crease = 1.;
    assert!(
        plan(
            &protected,
            &Operation::PrismaticBevel {
                edges: vec![e],
                width: 0.1,
                segments: 4,
                attribute_policy: Default::default(),
            }
        )
        .is_err()
    );
    let mut incompatible = m.clone();
    let fid = *incompatible
        .faces
        .iter()
        .find(|(_, f)| f.vertices.contains(&m.edges[&e].vertices[0]) && f.hole_names.is_empty())
        .unwrap()
        .0;
    incompatible
        .game_attributes
        .uv1
        .insert(fid, vec![[0., 0.]; incompatible.faces[&fid].vertices.len()]);
    assert!(
        plan(
            &incompatible,
            &Operation::PrismaticBevel {
                edges: vec![e],
                width: 0.1,
                segments: 4,
                attribute_policy: Default::default(),
            }
        )
        .is_err()
    );
    let mut tilted = m.clone();
    // A sheared longitudinal axis leaves oblique caps: deliberately unsupported.
    for p in tilted.vertices.values_mut() {
        p[0] += 0.2 * p[2];
    }
    validate(&tilted).unwrap();
    assert!(
        plan(
            &tilted,
            &Operation::PrismaticBevel {
                edges: vec![e],
                width: 0.1,
                segments: 4,
                attribute_policy: Default::default(),
            }
        )
        .is_err()
    );
    // Legacy operation remains intentionally convex-only.
    assert!(
        plan(
            &m,
            &Operation::BevelProfile {
                edges: vec![e],
                width: 0.1,
                segments: 4,
                attribute_policy: Default::default(),
            }
        )
        .is_err()
    );
}

#[test]
fn generated_charts_finish_four_reentrant_bore_edges_after_varying_attribute_authoring() {
    let mut m = housing();
    for (&id, face) in &mut m.faces {
        face.corner_uvs = face
            .vertices
            .iter()
            .map(|v| {
                let p = m.vertices[v];
                [id.0 as f32 + p[0], p[1] + 2. * p[2]]
            })
            .collect();
        m.game_attributes.uv1.insert(
            id,
            face.corner_uvs
                .iter()
                .map(|p| [p[0] * 2., p[1] * 3.])
                .collect(),
        );
        m.game_attributes.colors.insert(
            id,
            face.vertices
                .iter()
                .map(|v| {
                    let p = m.vertices[v];
                    [
                        0.3 + p[0] * 0.01,
                        0.4 + p[1] * 0.02,
                        0.5 + p[2] * 0.03,
                        0.8 + p[2] * 0.01,
                    ]
                })
                .collect(),
        );
    }
    let edges = vec![
        edge_at(&m, 2., 1.),
        edge_at(&m, -2., 1.),
        edge_at(&m, -2., -1.),
        edge_at(&m, 2., -1.),
    ];
    let p = plan(
        &m,
        &Operation::PrismaticBevel {
            edges,
            width: 0.2,
            segments: 4,
            attribute_policy: BevelAttributePolicy::GeneratedCharts,
        },
    )
    .unwrap();
    let out = evaluate_reference(&p).unwrap();
    closed(&out);
    assert_eq!(p.output_roles["bevel_faces"].len(), 16);
    for (&id, face) in &out.faces {
        if let Some(source) = m.faces.get(&id) {
            for (i, v) in face.vertices.iter().enumerate() {
                if let Some(j) = source.vertices.iter().position(|x| x == v) {
                    assert_eq!(face.corner_uvs[i], source.corner_uvs[j]);
                    assert_eq!(
                        out.game_attributes.uv1[&id][i],
                        m.game_attributes.uv1[&id][j]
                    );
                    assert_eq!(
                        out.game_attributes.colors[&id][i],
                        m.game_attributes.colors[&id][j]
                    );
                }
            }
        } else {
            assert_eq!(out.game_attributes.uv1[&id], face.corner_uvs);
        }
    }
    assert!(out.faces.values().any(|f| f.hole_names == vec!["opening"]));
}
