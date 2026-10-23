use mesh_model::{quad_junction::QuadJunctionTopology, quad_patch_replace::*, *};
use std::collections::BTreeSet;

fn fixture(curved: bool, attached: bool) -> PolyMesh {
    let mut text = String::new();
    for y in 0..5 {
        for x in 0..5 {
            let z = if curved {
                0.03 * (y as f32 - 2.).powi(2)
            } else {
                0.
            };
            text.push_str(&format!("v {x} {y} {z}\n"));
        }
    }
    // Explicit mixed source: two triangles, a quad, and a six-sided polygon.
    text.push_str("f 1 2 7\nf 1 7 6\nf 2 3 8 7\nf 3 4 5 10 9 8\n");
    for y in 1..4 {
        for x in 0..4 {
            let a = y * 5 + x + 1;
            text.push_str(&format!("f {a} {} {} {}\n", a + 1, a + 6, a + 5));
        }
    }
    if attached {
        text.push_str("v 5 0 0\nv 5 1 0\nf 5 26 27 10\n");
    }
    let mut mesh = obj::import_obj(&text, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh;
    for (&id, f) in &mut mesh.faces {
        f.material = 7;
        f.shading = FaceShading::Smooth;
        f.corner_uvs = f
            .vertices
            .iter()
            .map(|v| [mesh.vertices[v][0] / 4., mesh.vertices[v][1] / 4.])
            .collect();
        mesh.game_attributes.uv1.insert(
            id,
            f.corner_uvs.iter().map(|p| p.map(|x| x * 0.5)).collect(),
        );
        mesh.game_attributes.colors.insert(
            id,
            f.corner_uvs
                .iter()
                .map(|p| [p[0].min(1.), p[1].min(1.), 0.25, 1.])
                .collect(),
        );
    }
    mesh
}
fn params(curved: bool) -> QuadPatchReplaceParams {
    let index = |x: usize, y: usize| -> u32 {
        if y == 0 {
            x as u32
        } else if x == 4 {
            (4 + y) as u32
        } else if y == 4 {
            (12 - x) as u32
        } else if x == 0 {
            (16 - y) as u32
        } else {
            (16 + (y - 1) * 3 + x - 1) as u32
        }
    };
    let mut quads = vec![];
    for y in 0..4 {
        for x in 0..4 {
            quads.push([
                index(x, y),
                index(x + 1, y),
                index(x + 1, y + 1),
                index(x, y + 1),
            ]);
        }
    }
    QuadPatchReplaceParams {
        boundary_anchor: [0., 0., if curved { 0.12 } else { 0. }],
        anchor_tolerance: 1e-4,
        interior_points: (1..4)
            .flat_map(|y| {
                (1..4).map(move |x| {
                    [
                        x as f32,
                        y as f32,
                        if curved {
                            0.03 * (y as f32 - 2.).powi(2)
                        } else {
                            0.
                        },
                    ]
                })
            })
            .collect(),
        topology: QuadJunctionTopology::Authored { quads },
        max_distance: 0.02,
        reference: None,
    }
}
fn faces(m: &PolyMesh) -> Vec<FaceId> {
    m.faces.keys().copied().collect()
}
fn area_xy(m: &PolyMesh, ids: &[FaceId]) -> f64 {
    ids.iter()
        .map(|id| {
            let f = &m.faces[id];
            f.vertices
                .iter()
                .zip(f.vertices.iter().cycle().skip(1))
                .map(|(a, b)| {
                    let a = m.vertices[a];
                    let b = m.vertices[b];
                    f64::from(a[0]) * f64::from(b[1]) - f64::from(a[1]) * f64::from(b[0])
                })
                .sum::<f64>()
                * 0.5
        })
        .sum()
}

#[test]
fn mixed_disk_preserves_area_fields_boundary_and_unselected_faces() {
    let mut source = fixture(false, true);
    let selected = faces(&source)[..16].to_vec();
    assert_eq!(source.faces[&selected[0]].vertices.len(), 3);
    assert_eq!(source.faces[&selected[2]].vertices.len(), 4);
    assert_eq!(source.faces[&selected[3]].vertices.len(), 6);
    let outside = faces(&source)[16];
    for e in source.edges.values_mut() {
        let a = source.vertices[&e.vertices[0]];
        let b = source.vertices[&e.vertices[1]];
        if a[1] == 0. && b[1] == 0. {
            e.seam = true;
            e.crease = 0.4;
        }
    }
    let p = build(&source, &selected, &params(false)).unwrap();
    let out = evaluate_reference(&p).unwrap();
    validate(&out).unwrap();
    assert_eq!(out.faces[&outside], source.faces[&outside]);
    assert_eq!(
        out.game_attributes.uv1[&outside],
        source.game_attributes.uv1[&outside]
    );
    assert_eq!(
        out.game_attributes.colors[&outside],
        source.game_attributes.colors[&outside]
    );
    assert_eq!(out.faces.len(), 17);
    assert_eq!(out.vertices.len(), 27);
    assert_eq!(p.vertex_roles["boundary"].len(), 16);
    assert_eq!(p.vertex_roles["interior"].len(), 9);
    assert!(p.vertex_roles["poles_3"].is_empty());
    assert!(p.vertex_roles["poles_5"].is_empty());
    assert!((area_xy(&out, &p.output_roles["patch"]) - 16.).abs() < 1e-6);
    for v in &p.vertex_roles["boundary"] {
        assert_eq!(source.vertices[v], out.vertices[v]);
    }
    for e in &p.edge_roles["boundary"] {
        assert_eq!(source.edges[e], out.edges[e]);
    }
    for id in &selected {
        assert!(!out.faces.contains_key(id));
    }
    let retained = p.vertex_roles["boundary"]
        .iter()
        .copied()
        .collect::<BTreeSet<_>>();
    for v in selected
        .iter()
        .flat_map(|f| &source.faces[f].vertices)
        .filter(|v| !retained.contains(v))
    {
        assert!(!out.vertices.contains_key(v));
    }
    for id in &p.output_roles["patch"] {
        let f = &out.faces[id];
        assert_eq!(f.vertices.len(), 4);
        assert_eq!(f.material, 7);
        assert_eq!(f.shading, FaceShading::Smooth);
        assert_eq!(p.provenance[id], selected);
        for (i, v) in f.vertices.iter().enumerate() {
            let point = out.vertices[v];
            assert!((f.corner_uvs[i][0] - point[0] / 4.).abs() < 1e-6);
            assert!((f.corner_uvs[i][1] - point[1] / 4.).abs() < 1e-6);
            assert_eq!(
                out.game_attributes.uv1[id][i],
                f.corner_uvs[i].map(|x| x * 0.5)
            );
            assert_eq!(
                out.game_attributes.colors[id][i],
                [f.corner_uvs[i][0], f.corner_uvs[i][1], 0.25, 1.]
            );
        }
    }
}

#[test]
fn triangulated_quad_can_be_replaced_without_interior_guides() {
    let mut m = obj::import_obj(
        "v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nf 1 2 4\nf 2 3 4\n",
        &obj::ImportOptions::default(),
        1,
    )
    .unwrap()
    .mesh;
    // Shared selected-side corner samples are explicitly coherent.
    for f in m.faces.values_mut() {
        f.corner_uvs = f
            .vertices
            .iter()
            .map(|v| [m.vertices[v][0], m.vertices[v][1]])
            .collect();
    }
    let p = QuadPatchReplaceParams {
        boundary_anchor: [0.; 3],
        anchor_tolerance: 1e-4,
        interior_points: vec![],
        topology: QuadJunctionTopology::Authored {
            quads: vec![[0, 1, 2, 3]],
        },
        max_distance: 0.02,
        reference: None,
    };
    let result = build(&m, &faces(&m), &p).unwrap();
    let out = evaluate_reference(&result).unwrap();
    assert_eq!(
        (out.vertices.len(), out.edges.len(), out.faces.len()),
        (4, 4, 1)
    );
    assert!(result.vertex_roles["interior"].is_empty());
    assert!((area_xy(&out, &faces(&out)) - 1.).abs() < 1e-8);
}

#[test]
fn curved_mixed_cage_accepts_two_smooth_subdivision_levels() {
    let m = fixture(true, false);
    let p = build(&m, &faces(&m), &params(true)).unwrap();
    let mut out = evaluate_reference(&p).unwrap();
    for (level, expected) in [(1, 64), (2, 256)] {
        out =
            evaluate_reference(&plan(&out, &Operation::Subdivide { faces: faces(&out) }).unwrap())
                .unwrap();
        validate(&out).unwrap();
        assert_eq!(out.faces.len(), expected, "level {level}");
        assert!(
            out.faces
                .values()
                .all(|f| f.vertices.len() == 4 && f.shading == FaceShading::Smooth)
        );
        assert_eq!(
            out.vertices.len() as isize - out.edges.len() as isize + out.faces.len() as isize,
            1
        );
        assert!(
            out.vertices
                .values()
                .all(|p| p.iter().all(|x| x.is_finite()))
        );
        assert!(out.vertices.values().map(|p| p[2]).fold(0., f32::max) > 0.08);
    }
}

#[test]
fn seams_discontinuous_fields_bad_graphs_and_shape_error_reject_atomically() {
    let base = fixture(false, false);
    let ids = faces(&base);
    let valid = params(false);
    let mut seam = base.clone();
    let internal = *seam
        .edges
        .iter()
        .find(|(_, e)| {
            seam.faces
                .values()
                .filter(|f| e.vertices.iter().all(|v| f.vertices.contains(v)))
                .count()
                == 2
        })
        .unwrap()
        .0;
    seam.edges.get_mut(&internal).unwrap().seam = true;
    let mut crease = base.clone();
    crease.edges.get_mut(&internal).unwrap().crease = 0.5;
    let mut uv = base.clone();
    uv.faces.get_mut(&ids[0]).unwrap().corner_uvs[0][0] += 0.1;
    let mut uv1 = base.clone();
    uv1.game_attributes.uv1.get_mut(&ids[0]).unwrap()[0][0] += 0.1;
    let mut colors = base.clone();
    colors.game_attributes.colors.get_mut(&ids[0]).unwrap()[0][0] += 0.1;
    let mut material = base.clone();
    material.faces.get_mut(&ids[0]).unwrap().material = 99;
    let mut channel = base.clone();
    channel.game_attributes.colors.remove(&ids[0]);
    for source in [seam, crease, uv, uv1, colors, material, channel] {
        let saved = source.clone();
        assert!(build(&source, &ids, &valid).is_err());
        assert_eq!(source, saved);
    }
    let mut moved = valid.clone();
    moved.interior_points[4][2] = 0.2;
    let err = build(&base, &ids, &moved).unwrap_err();
    assert!(err.to_string().contains("max_distance"), "{err}");
    let mut reverse = valid.clone();
    if let QuadJunctionTopology::Authored { quads } = &mut reverse.topology {
        quads[0].reverse();
    }
    let mut unused = valid.clone();
    unused.interior_points.push([2., 2., 0.]);
    let mut outside = valid.clone();
    if let QuadJunctionTopology::Authored { quads } = &mut outside.topology {
        quads[0][0] = 999;
    }
    for p in [reverse, unused, outside] {
        assert!(build(&base, &ids, &p).is_err());
    }
    assert!(build(&base, &[ids[0], ids[15]], &valid).is_err());
    let mut duplicate = ids.clone();
    duplicate.push(ids[0]);
    assert!(build(&base, &duplicate, &valid).is_err());
    assert_eq!(base, fixture(false, false));
}

#[test]
fn whole_surface_bound_rejects_a_retired_interior_bump_with_fixed_boundary() {
    let mut m = obj::import_obj(
        "v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nv 0.2 0.1 0.2\nf 1 2 5\nf 2 3 5\nf 3 4 5\nf 4 1 5\n",
        &obj::ImportOptions::default(),
        1,
    )
    .unwrap()
    .mesh;
    for f in m.faces.values_mut() {
        f.corner_uvs = f
            .vertices
            .iter()
            .map(|v| [m.vertices[v][0], m.vertices[v][1]])
            .collect();
    }
    let mut p = QuadPatchReplaceParams {
        boundary_anchor: [0.; 3],
        anchor_tolerance: 1e-4,
        interior_points: vec![],
        topology: QuadJunctionTopology::Authored {
            quads: vec![[0, 1, 2, 3]],
        },
        max_distance: 0.01,
        reference: None,
    };
    let saved = m.clone();
    let error = build(&m, &faces(&m), &p).unwrap_err();
    assert!(error.to_string().contains("max_distance"), "{error}");
    assert_eq!(m, saved);
    p.max_distance = f32::from_bits(0.2f32.to_bits() - 1);
    assert!(build(&m, &faces(&m), &p).is_err());
    p.max_distance = 0.2;
    let out = evaluate_reference(&build(&m, &faces(&m), &p).unwrap()).unwrap();
    assert!(out.vertices.values().all(|v| v[2] == 0.));
}
