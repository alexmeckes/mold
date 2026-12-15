use mesh_model::{
    game::{
        GameOperation, Surface,
        uv_quality::{self, Limits, Options},
    },
    *,
};
fn mesh() -> PolyMesh {
    evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Game(GameOperation::Create {
                surface: Surface::Grid {
                    size: [2.; 2],
                    divisions: [1; 2],
                },
                origin: [0.; 3],
                material: 0,
            }),
        )
        .unwrap(),
    )
    .unwrap()
}
fn options(limits: Limits) -> Options {
    Options {
        channel: 0,
        texture_size: [100, 400],
        limits,
        hotspot_limit: 16,
    }
}
fn assess(m: &PolyMesh, o: &Options) -> Result<uv_quality::Assessment, ModelError> {
    uv_quality::assess(m, &m.faces.keys().copied().collect::<Vec<_>>(), o)
}
#[test]
fn analytic_density_anisotropy_and_immutability() {
    let mut m = mesh();
    for f in m.faces.values_mut() {
        for uv in &mut f.corner_uvs {
            uv[0] *= 2.;
        }
    }
    let before = m.clone();
    let o = options(Limits {
        maximum_anisotropy: Some(1.5),
        minimum_texels_per_unit: Some(100.),
        maximum_texels_per_unit: Some(200.),
        maximum_density_ratio: Some(1.),
        ..Default::default()
    });
    let a = assess(&m, &o).unwrap();
    assert!(!a.passed);
    assert!((a.anisotropy_max.unwrap() - 2.).abs() < 1e-12);
    assert!((a.density_min - 200f64.sqrt() * 10.).abs() < 1e-10);
    assert_eq!(a.density_ratio, Some(1.));
    assert_eq!(m, before);
    assert_eq!(a.options, o);
}
#[test]
fn mirror_degenerate_and_bounded_witnesses() {
    let mut m = mesh();
    for f in m.faces.values_mut() {
        for uv in &mut f.corner_uvs {
            uv[0] = 1. - uv[0];
        }
    }
    let a = assess(
        &m,
        &options(Limits {
            maximum_mirrored_triangles: Some(0),
            ..Default::default()
        }),
    )
    .unwrap();
    assert_eq!(a.mirrored_triangles, 2);
    assert!(!a.passed);
    for f in m.faces.values_mut() {
        for uv in &mut f.corner_uvs {
            *uv = [0.; 2];
        }
    }
    let mut o = options(Limits {
        maximum_anisotropy: Some(2.),
        maximum_density_ratio: Some(2.),
        maximum_degenerate_triangles: Some(0),
        ..Default::default()
    });
    o.hotspot_limit = 1;
    let a = assess(&m, &o).unwrap();
    assert!(!a.passed);
    assert_eq!(a.degenerate_triangles, 2);
    assert_eq!(a.anisotropy_max, None);
    assert_eq!(a.density_ratio, None);
    assert_eq!(a.witnesses.len(), 1);
    assert!(a.witnesses_truncated);
    o.hotspot_limit = 0;
    let a = assess(&m, &o).unwrap();
    assert!(a.witnesses.is_empty());
    assert!(a.witnesses_truncated);
}
#[test]
fn boundary_contact_and_exact_atlas_bounds() {
    let mut m = mesh();
    let o = options(Limits {
        maximum_overlap_pairs: Some(0),
        maximum_out_of_tile_charts: Some(0),
        ..Default::default()
    });
    let a = assess(&m, &o).unwrap();
    assert!(a.passed);
    assert_eq!(a.overlap_pair_count, 0);
    for f in m.faces.values_mut() {
        for uv in &mut f.corner_uvs {
            uv[0] += 0.01;
        }
    }
    let a = assess(&m, &o).unwrap();
    assert!(!a.passed);
    assert_eq!(a.out_of_tile_charts, 1);
}
#[test]
fn missing_uv_and_invalid_policy_reject() {
    let m = mesh();
    assert!(assess(&m, &options(Limits::default())).is_err());
    for bad in [0.9, f64::NAN, f64::INFINITY] {
        assert!(
            assess(
                &m,
                &options(Limits {
                    maximum_anisotropy: Some(bad),
                    ..Default::default()
                })
            )
            .is_err()
        );
    }
    let mut o = options(Limits {
        maximum_overlap_pairs: Some(0),
        ..Default::default()
    });
    o.channel = 1;
    assert!(assess(&m, &o).is_err());
    o.channel = 0;
    o.hotspot_limit = 65;
    assert!(assess(&m, &o).is_err());
    let id = *m.faces.keys().next().unwrap();
    assert!(
        uv_quality::assess(
            &m,
            &[id, id],
            &options(Limits {
                maximum_overlap_pairs: Some(0),
                ..Default::default()
            })
        )
        .is_err()
    );
    assert!(
        assess(
            &m,
            &options(Limits {
                minimum_texels_per_unit: Some(2.),
                maximum_texels_per_unit: Some(1.),
                ..Default::default()
            })
        )
        .is_err()
    );
}
#[test]
fn positive_overlap_pairs_have_bounded_pair_witnesses() {
    let mut m = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Game(GameOperation::Create {
                surface: Surface::Grid {
                    size: [2.; 2],
                    divisions: [2, 1],
                },
                origin: [0.; 3],
                material: 0,
            }),
        )
        .unwrap(),
    )
    .unwrap();
    // Give the disconnected UV charts identical local square coordinates.
    for f in m.faces.values_mut() {
        let low = f
            .corner_uvs
            .iter()
            .map(|p| p[0])
            .fold(f32::INFINITY, f32::min);
        let high = f
            .corner_uvs
            .iter()
            .map(|p| p[0])
            .fold(f32::NEG_INFINITY, f32::max);
        for uv in &mut f.corner_uvs {
            uv[0] = (uv[0] - low) / (high - low);
        }
    }
    let mut o = options(Limits {
        maximum_overlap_pairs: Some(0),
        ..Default::default()
    });
    o.hotspot_limit = 1;
    let a = assess(&m, &o).unwrap();
    assert!(!a.passed);
    assert!(a.overlap_pair_count > 0);
    assert_eq!(a.witnesses.len(), 1);
    assert!(a.witnesses[0].other_face.is_some());
    assert!(a.witnesses[0].actual.unwrap() > 0.);
}

#[test]
fn valid_uv1_and_source_budget_preflight() {
    let mut m = mesh();
    m.game_attributes.uv1 = m
        .faces
        .iter()
        .map(|(&id, f)| (id, f.corner_uvs.clone()))
        .collect();
    let mut o = options(Limits {
        maximum_anisotropy: Some(1.),
        maximum_overlap_pairs: Some(0),
        ..Default::default()
    });
    o.channel = 1;
    let before = m.clone();
    let a = assess(&m, &o).unwrap();
    assert!(a.passed);
    assert_eq!(a.options.channel, 1);
    assert_eq!(a.anisotropy_max, Some(1.));
    assert_eq!(m, before);

    // Deliberately invalid coordinates would fail mesh validation if it ran first.
    for id in 10_000u64..12_049 {
        m.vertices.insert(id.into(), [f32::NAN; 3]);
    }
    let error = assess(&m, &o).unwrap_err().to_string();
    assert!(error.contains("UV quality source budget"), "{error}");
}
