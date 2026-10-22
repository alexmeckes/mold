use mesh_model::{
    game::{self, Edit, GameOperation, Surface, UvPin},
    *,
};
fn create(divisions: [u32; 2]) -> PolyMesh {
    evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Game(GameOperation::Create {
                surface: Surface::Grid {
                    size: [2.; 2],
                    divisions,
                },
                origin: [0.; 3],
                material: 0,
            }),
        )
        .unwrap(),
    )
    .unwrap()
}
fn ids(m: &PolyMesh) -> Vec<FaceId> {
    m.faces.keys().copied().collect()
}
fn edit(m: &PolyMesh, e: Edit) -> PolyMesh {
    evaluate_reference(
        &plan(
            m,
            &Operation::Game(GameOperation::Edit {
                faces: ids(m),
                edit: e,
            }),
        )
        .unwrap(),
    )
    .unwrap()
}
fn disk() -> PolyMesh {
    edit(
        &create([3; 2]),
        Edit::UnwrapDisk {
            channel: 0,
            padding: 0.02,
        },
    )
}
fn ratio(m: &PolyMesh) -> f64 {
    let r = game::uv_diagnostics::inspect(m, &ids(m), 0, [1024; 2]).unwrap();
    r.triangles
        .iter()
        .map(|t| t.stretch_max.unwrap() / t.stretch_min.unwrap())
        .sum::<f64>()
        / r.triangles.len() as f64
}
#[test]
fn conformal_solve_reduces_measured_distortion_and_preserves_attributes() {
    let mut m = disk();
    for (&id, f) in &m.faces {
        m.game_attributes
            .colors
            .insert(id, vec![[0.2, 0.3, 0.4, 1.]; 4]);
        m.game_attributes.uv1.insert(id, f.corner_uvs.clone());
    }
    let before = m.clone();
    let faces = ids(&m);
    let distortion = ratio(&m);
    let report = game::uv_authoring::conformal(&mut m, &faces, 0, &[]).unwrap();
    assert!(report.after_energy < report.before_energy * 0.001);
    assert!(ratio(&m) < distortion * 0.8);
    assert_eq!(m.vertices, before.vertices);
    assert_eq!(m.game_attributes, before.game_attributes);
    let mut repeated = before;
    let mut reversed = faces;
    reversed.reverse();
    assert_eq!(
        game::uv_authoring::conformal(&mut repeated, &reversed, 0, &[]).unwrap(),
        report
    );
    assert_eq!(m, repeated);
}
#[test]
fn warped_chart_and_explicit_pins_have_lower_energy_and_exact_targets() {
    let mut m = create([3; 2]);
    let v = *m.vertices.keys().nth(5).unwrap();
    m.vertices.get_mut(&v).unwrap()[2] = 0.4;
    for f in m.faces.values_mut() {
        f.quad_diagonal = Some(QuadDiagonal::ZeroTwo);
    }
    let mut m = edit(
        &m,
        Edit::UnwrapDisk {
            channel: 0,
            padding: 0.02,
        },
    );
    let faces = ids(&m);
    let pins = vec![
        UvPin {
            face_index: 0,
            corner: 0,
            uv: m.faces[&faces[0]].corner_uvs[0],
        },
        UvPin {
            face_index: 8,
            corner: 2,
            uv: m.faces[&faces[8]].corner_uvs[2],
        },
    ];
    let report = game::uv_authoring::conformal(&mut m, &faces, 0, &pins).unwrap();
    assert!(report.after_energy < report.before_energy);
    for pin in pins {
        assert_eq!(
            m.faces[&faces[pin.face_index as usize]].corner_uvs[pin.corner as usize],
            pin.uv
        );
    }
    assert!(
        game::uv_diagnostics::inspect(&m, &faces, 0, [1024; 2])
            .unwrap()
            .overlaps
            .is_empty()
    );
}
fn split() -> (PolyMesh, u32) {
    let m = create([2, 1]);
    let mut m = edit(
        &m,
        Edit::UnwrapPack {
            channel: 0,
            padding: 0.02,
        },
    );
    let first = ids(&m)[0];
    let f = &m.faces[&first];
    let corner = f
        .boundary_corner_pairs()
        .unwrap()
        .iter()
        .find(|&&(i, j)| {
            m.faces.iter().any(|(&id, g)| {
                id != first
                    && g.vertices.contains(&f.vertices[i])
                    && g.vertices.contains(&f.vertices[j])
            })
        })
        .unwrap()
        .0;
    for &id in m.faces.keys() {
        m.game_attributes.uv1.insert(id, vec![[0.3, 0.7]; 4]);
    }
    for e in m.edges.values_mut() {
        e.crease = 0.5;
    }
    (m, corner as u32)
}
#[test]
fn stitching_aligns_shared_edge_and_clears_only_compatible_seam() {
    let (mut m, corner) = split();
    let before = m.clone();
    let faces = ids(&m);
    assert_eq!(
        game::uv_diagnostics::inspect(&m, &faces, 0, [512; 2])
            .unwrap()
            .charts
            .len(),
        2
    );
    game::uv_authoring::stitch(&mut m, &faces, 0, 0, corner).unwrap();
    let r = game::uv_diagnostics::inspect(&m, &faces, 0, [512; 2]).unwrap();
    assert_eq!(r.charts.len(), 1);
    assert!(r.overlaps.is_empty());
    assert_eq!(m.game_attributes, before.game_attributes);
    assert_eq!(m.vertices, before.vertices);
    assert!(
        m.edges.values().filter(|e| !e.seam).count()
            > before.edges.values().filter(|e| !e.seam).count()
    );
    assert!(m.edges.values().all(|e| e.crease == 0.5));
    let (mut m, corner) = split();
    let faces = ids(&m);
    m.game_attributes
        .uv1
        .get_mut(&faces[1])
        .unwrap()
        .fill([0.8, 0.8]);
    let before = m.clone();
    assert!(game::uv_authoring::stitch(&mut m, &faces, 0, 0, corner).is_err());
    assert_eq!(m, before);
}
#[test]
fn packing_matches_density_in_rectangular_texture_without_rescaling_no_fit() {
    let (mut m, _) = split();
    let faces = ids(&m);
    game::uv_authoring::pack_density(&mut m, &faces, 0, 64., [512, 256], 4).unwrap();
    let report = game::uv_diagnostics::inspect(&m, &faces, 0, [512, 256]).unwrap();
    assert!(report.overlaps.is_empty());
    for t in &report.triangles {
        assert!((t.texels_per_unit - 64.).abs() < 1e-4);
    }
    assert!(
        report
            .charts
            .iter()
            .all(|c| c.uv_min.iter().all(|&v| v > 0.) && c.uv_max.iter().all(|&v| v < 1.))
    );
    let before = m.clone();
    assert!(game::uv_authoring::pack_density(&mut m, &faces, 0, 2048., [128; 2], 4).is_err());
    assert_eq!(m, before);
}
#[test]
fn malformed_pins_and_overlapping_inputs_reject_atomically() {
    let mut m = disk();
    let faces = ids(&m);
    let before = m.clone();
    for pins in [
        vec![UvPin {
            face_index: 0,
            corner: 0,
            uv: [0., 0.],
        }],
        vec![UvPin {
            face_index: 99,
            corner: 0,
            uv: [0., 0.],
        }],
        vec![UvPin {
            face_index: 0,
            corner: 0,
            uv: [f32::NAN, 0.],
        }],
        vec![
            UvPin {
                face_index: 0,
                corner: 0,
                uv: [0., 0.],
            },
            UvPin {
                face_index: 0,
                corner: 2,
                uv: [0., 0.],
            },
        ],
    ] {
        assert!(game::uv_authoring::conformal(&mut m, &faces, 0, &pins).is_err());
        assert_eq!(m, before);
    }
    let f = faces[1];
    m.faces.get_mut(&f).unwrap().corner_uvs = m.faces[&faces[0]].corner_uvs.clone();
    let before = m.clone();
    assert!(game::uv_authoring::conformal(&mut m, &faces, 0, &[]).is_err());
    assert_eq!(m, before);
}

#[test]
fn moved_pin_report_separates_original_and_constrained_energy() {
    let mut m = create([2; 2]);
    let faces = ids(&m);
    let pins = vec![
        UvPin {
            face_index: 0,
            corner: 0,
            uv: [2., 2.],
        },
        UvPin {
            face_index: 3,
            corner: 2,
            uv: [4., 4.],
        },
    ];
    let r = game::uv_authoring::conformal(&mut m, &faces, 0, &pins).unwrap();
    assert!(r.before_energy < 1e-12);
    assert!(r.constrained_baseline_energy > 1.);
    assert!(r.after_energy < r.constrained_baseline_energy * 1e-5);
    for p in pins {
        assert_eq!(
            m.faces[&faces[p.face_index as usize]].corner_uvs[p.corner as usize],
            p.uv
        );
    }
}

#[test]
fn tiny_chart_density_quantization_rejects_without_mutation() {
    let mut m = create([1, 1]);
    for p in m.vertices.values_mut() {
        for v in p {
            *v *= 1e-6;
        }
    }
    let before = m.clone();
    let faces = ids(&m);
    let error = game::uv_authoring::pack_density(&mut m, &faces, 0, 64., [512, 256], 4)
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("density") && error.contains("rounding"),
        "{error}"
    );
    assert_eq!(m, before);
}

#[test]
fn tiny_world_perturbation_does_not_reorder_equal_height_chart_placements() {
    let (mut exact, _) = split();
    let faces = ids(&exact);
    let mut perturbed = exact.clone();
    let right = perturbed.faces[&faces[1]].vertices.clone();
    for v in right {
        let p = perturbed.vertices.get_mut(&v).unwrap();
        if p[0] > 0. && p[1] > 0. {
            p[1] = f32::from_bits(p[1].to_bits() + 1);
        }
    }
    game::uv_authoring::pack_density(&mut exact, &faces, 0, 64., [512, 256], 4).unwrap();
    game::uv_authoring::pack_density(&mut perturbed, &faces, 0, 64., [512, 256], 4).unwrap();
    for id in faces {
        for (a, b) in exact.faces[&id]
            .corner_uvs
            .iter()
            .zip(&perturbed.faces[&id].corner_uvs)
        {
            for k in 0..2 {
                assert!(
                    (a[k] - b[k]).abs() < 1e-6,
                    "chart moved after one-ULP world perturbation: {a:?} {b:?}"
                );
            }
        }
    }
}

#[test]
fn automatic_boundary_anchors_stay_stable_under_one_ulp_geometry_change() {
    let mut a = create([3; 2]);
    let mut b = a.clone();
    let vertex = *b.vertices.keys().next_back().unwrap();
    b.vertices.get_mut(&vertex).unwrap()[0] = f32::from_bits(1f32.to_bits() + 1);
    a = edit(
        &a,
        Edit::UnwrapDisk {
            channel: 0,
            padding: 0.02,
        },
    );
    b = edit(
        &b,
        Edit::UnwrapDisk {
            channel: 0,
            padding: 0.02,
        },
    );
    let faces = ids(&a);
    game::uv_authoring::conformal(&mut a, &faces, 0, &[]).unwrap();
    game::uv_authoring::conformal(&mut b, &faces, 0, &[]).unwrap();
    game::uv_authoring::pack_density(&mut a, &faces, 0, 64., [512; 2], 4).unwrap();
    game::uv_authoring::pack_density(&mut b, &faces, 0, 64., [512; 2], 4).unwrap();
    for id in faces {
        for (x, y) in a.faces[&id].corner_uvs.iter().zip(&b.faces[&id].corner_uvs) {
            for k in 0..2 {
                assert!(
                    (x[k] - y[k]).abs() < 1e-6,
                    "chart changed orientation under tiny geometry change: {x:?} {y:?}"
                );
            }
        }
    }
}
