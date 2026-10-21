use mesh_model::{
    game::{self, Edit, GameOperation, Surface},
    *,
};
fn create(surface: Surface) -> PolyMesh {
    evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Game(GameOperation::Create {
                surface,
                origin: [0.; 3],
                material: 0,
            }),
        )
        .unwrap(),
    )
    .unwrap()
}
fn grid() -> PolyMesh {
    create(Surface::Grid {
        size: [2.; 2],
        divisions: [3; 2],
    })
}
fn ids(m: &PolyMesh) -> Vec<FaceId> {
    m.faces.keys().copied().collect()
}
fn unwrap(m: &PolyMesh, channel: u32) -> PolyMesh {
    evaluate_reference(
        &plan(
            m,
            &Operation::Game(GameOperation::Edit {
                faces: ids(m),
                edit: Edit::UnwrapDisk {
                    channel,
                    padding: 0.01,
                },
            }),
        )
        .unwrap(),
    )
    .unwrap()
}
fn sweep(curved: bool) -> PolyMesh {
    create(Surface::BezierSweep {
        control_points: if curved {
            [[0., 0., 0.], [0., 0., 1.], [1., 0., 2.], [2., 0., 2.]]
        } else {
            [[0., 0., 0.], [0., 0., 1.], [0., 0., 2.], [0., 0., 3.]]
        },
        segments: 6,
        sides: 8,
        radius: [0.1; 2],
        width: [0.1; 2],
        roll: [0.; 2],
        up: [1., 0., 0.],
        capped: false,
    })
}
fn mark_longitudinal_seam(m: &mut PolyMesh) {
    // The sweep's UV0 identifies the single longitudinal wrap seam.
    let mut by_edge = std::collections::BTreeMap::<[VertexId; 2], Vec<[[f32; 2]; 2]>>::new();
    for f in m.faces.values() {
        for (i, j) in f.boundary_corner_pairs().unwrap() {
            let mut e = [f.vertices[i], f.vertices[j]];
            let mut uv = [f.corner_uvs[i], f.corner_uvs[j]];
            if e[0] > e[1] {
                e.swap(0, 1);
                uv.swap(0, 1);
            }
            by_edge.entry(e).or_default().push(uv);
        }
    }
    for e in m.edges.values_mut() {
        let mut key = e.vertices;
        key.sort();
        e.seam = by_edge[&key].len() == 2 && by_edge[&key][0] != by_edge[&key][1];
    }
}
#[test]
fn nonplanar_cylinder_and_cable_flatten_as_one_continuous_chart() {
    for curved in [false, true] {
        let mut m = sweep(curved);
        mark_longitudinal_seam(&mut m);
        let source = m.clone();
        let output = unwrap(&m, 1);
        assert_eq!(source.vertices, output.vertices);
        assert_eq!(source.faces, output.faces);
        assert_eq!(source.edges, output.edges);
        let report = game::uv_diagnostics::inspect(&output, &ids(&output), 1, [1024; 2]).unwrap();
        assert_eq!(report.charts.len(), 1);
        assert!(report.overlaps.is_empty());
        assert!(
            report
                .triangles
                .iter()
                .all(|t| t.signed_uv_area > 0. && t.stretch_min.unwrap() > 0.)
        );
        assert!(report.density_ratio.unwrap().is_finite());
        assert_eq!(output, unwrap(&m, 1));
    }
}
#[test]
fn warped_quads_and_other_attributes_survive_disk_unwrap() {
    let mut m = grid();
    let last = *m.vertices.keys().next_back().unwrap();
    m.vertices.get_mut(&last).unwrap()[2] = 0.25;
    for (&id, f) in &mut m.faces {
        f.quad_diagonal = Some(QuadDiagonal::ZeroTwo);
        m.game_attributes
            .colors
            .insert(id, vec![[0.2, 0.3, 0.4, 1.]; 4]);
        m.game_attributes.uv1.insert(id, f.corner_uvs.clone());
    }
    validate(&m).unwrap();
    let previous = m.game_attributes.clone();
    let result = unwrap(&m, 0);
    assert_eq!(result.game_attributes, previous);
    assert!(
        game::uv_diagnostics::inspect(&result, &ids(&result), 0, [256, 512])
            .unwrap()
            .overlaps
            .is_empty()
    );
}
#[test]
fn no_seam_closed_holed_and_excessive_charts_reject_atomically() {
    let mut m = sweep(true);
    for e in m.edges.values_mut() {
        e.seam = false;
    }
    let mut attempted = m.clone();
    assert!(game::curved_uv::unwrap(&mut attempted, &ids(&m), 0, 0.01).is_err());
    assert_eq!(m, attempted);
    let mut m = create(Surface::SegmentedBox {
        size: [2.; 3],
        divisions: [1; 3],
    });
    for e in m.edges.values_mut() {
        e.seam = false;
    }
    let before = m.clone();
    assert!(game::curved_uv::unwrap(&mut m, &ids(&before), 0, 0.01).is_err());
    assert_eq!(m, before);
    let mut m = grid();
    let before = m.clone();
    assert!(game::curved_uv::unwrap(&mut m, &ids(&before), 2, 0.01).is_err());
    assert_eq!(m, before);
}
#[test]
fn diagnostics_find_real_triangle_overlap_and_density_changes() {
    let m = grid();
    let report = game::uv_diagnostics::inspect(&m, &ids(&m), 0, [1024; 2]).unwrap();
    assert!(report.overlaps.is_empty());
    assert!((report.density_ratio.unwrap() - 1.).abs() < 1e-6);
    let mut m = m;
    let first = *m.faces.keys().next().unwrap();
    let second = *m.faces.keys().nth(1).unwrap();
    m.faces.get_mut(&second).unwrap().corner_uvs = m.faces[&first].corner_uvs.clone();
    let report = game::uv_diagnostics::inspect(&m, &ids(&m), 0, [1024; 2]).unwrap();
    assert!(!report.overlaps.is_empty());
    assert!(report.overlaps.iter().all(|o| o.uv_area > 0.));
    serde_json::to_string(&report).unwrap();
    let f = m.faces.get_mut(&first).unwrap();
    for uv in &mut f.corner_uvs {
        uv[0] *= 0.5;
        uv[1] *= 0.5;
    }
    let report = game::uv_diagnostics::inspect(&m, &ids(&m), 0, [1024; 2]).unwrap();
    assert!(report.density_ratio.unwrap() > 1.9);
}

#[test]
fn overlap_clipping_excludes_aabb_only_contacts_and_reports_degenerate_uvs() {
    let mut m = grid();
    let faces = ids(&m)[..2].to_vec();
    m.faces.get_mut(&faces[0]).unwrap().corner_uvs = vec![[0., 0.], [1., 0.], [0., 1.], [0., 1.]];
    m.faces.get_mut(&faces[1]).unwrap().corner_uvs =
        vec![[1., 1.], [1., 0.6], [0.6, 1.], [0.6, 1.]];
    let r = game::uv_diagnostics::inspect(&m, &faces, 0, [512; 2]).unwrap();
    assert!(r.overlaps.is_empty());
    assert!(
        r.triangles
            .iter()
            .any(|t| t.stretch_min.is_none() && t.texels_per_unit == 0.)
    );
    assert_eq!(r.density_ratio, None);
    assert!(game::uv_diagnostics::inspect(&m, &faces, 1, [512; 2]).is_err());
}

#[test]
fn solve_budget_and_duplicate_selection_fail_without_mutation() {
    let mut m = create(Surface::Grid {
        size: [2.; 2],
        divisions: [24; 2],
    });
    let before = m.clone();
    assert!(game::curved_uv::unwrap(&mut m, &ids(&before), 0, 0.01).is_err());
    assert_eq!(before, m);
    let mut m = grid();
    let before = m.clone();
    let id = ids(&m)[0];
    assert!(game::curved_uv::unwrap(&mut m, &[id, id], 0, 0.01).is_err());
    assert_eq!(before, m);
}

#[test]
fn diagnostics_never_publish_nonfinite_stretch_for_finite_extreme_inputs() {
    let mut m = create(Surface::Grid {
        size: [2e-40; 2],
        divisions: [1; 2],
    });
    for face in m.faces.values_mut() {
        face.corner_uvs = vec![[0., 0.], [1e38, 0.], [1e38, 1e37], [0., 1e37]];
    }
    validate(&m).unwrap();
    let report = game::uv_diagnostics::inspect(&m, &ids(&m), 0, [1024; 2]).unwrap();
    assert!(
        report
            .triangles
            .iter()
            .all(|t| t.stretch_min.is_some_and(f64::is_finite)
                && t.stretch_max.is_some_and(f64::is_finite)
                && t.texels_per_unit.is_finite())
    );
}

#[test]
fn public_partial_unwrap_marks_new_uv_discontinuities() {
    let m = grid();
    let selected = ids(&m)[0];
    let p = plan(
        &m,
        &Operation::Game(GameOperation::Edit {
            faces: vec![selected],
            edit: Edit::UnwrapDisk {
                channel: 0,
                padding: 0.01,
            },
        }),
    )
    .unwrap();
    let out = evaluate_reference(&p).unwrap();
    assert_eq!(m.vertices, out.vertices);
    assert!(out.edges.iter().any(|(id, e)| e.seam && !m.edges[id].seam));
    for (&id, f) in &m.faces {
        if id != selected {
            assert_eq!(f, &out.faces[&id]);
        }
    }
}
