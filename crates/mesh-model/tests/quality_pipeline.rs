use mesh_model::{
    game::{
        GameOperation, Surface,
        derived::{
            self, LodMethod, LodOptions, LodQualityLimits, QualityLodPipelineOptions,
            QualityLodPipelineStatus,
        },
    },
    quality, *,
};

fn sphere() -> PolyMesh {
    evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Game(GameOperation::Create {
                surface: Surface::Icosphere {
                    radius: 1.,
                    subdivisions: 1,
                },
                origin: [0.; 3],
                material: 0,
            }),
        )
        .unwrap(),
    )
    .unwrap()
}

fn options(target_triangles: usize) -> QualityLodPipelineOptions {
    QualityLodPipelineOptions {
        triangle_repair: None,
        target_triangles,
        max_error: 0.5,
        lod: LodOptions {
            method: LodMethod::Qem,
            ..Default::default()
        },
        limits: LodQualityLimits {
            minimum_triangle_shape: Some(0.2),
            max_evaluations: 4,
            ..Default::default()
        },
    }
}

#[test]
fn accepted_noop_retains_reports_and_source() {
    let source = sphere();
    let before = source.clone();
    let settings = options(80);
    let result = derived::derive_quality_lod(&source, &settings).unwrap();
    assert!(result.accepted);
    assert_eq!(result.status, QualityLodPipelineStatus::Accepted);
    assert_eq!(result.target_reached, Some(true));
    assert_eq!(result.quality_passed, Some(true));
    assert_eq!(result.attributes_passed, Some(true));
    assert!(!result.repair.changed);
    assert_eq!(result.reduction.as_ref().unwrap().lod.mesh, source);
    assert_eq!(result.options, settings);
    assert_eq!(
        result.original_quality,
        Some(quality::inspect(&source, Some(&source), &settings.limits.quality).unwrap())
    );
    assert_eq!(source, before);
}

#[test]
fn failed_repair_skips_reduction_and_final_inspections() {
    let source = sphere();
    let mut settings = options(80);
    settings.limits.minimum_triangle_shape = Some(0.99);
    let result = derived::derive_quality_lod(&source, &settings).unwrap();
    assert!(!result.accepted);
    assert_eq!(result.status, QualityLodPipelineStatus::RepairFailed);
    assert!(!result.repair.success);
    assert!(result.reduction.is_none());
    assert!(result.original_quality.is_none());
    assert!(result.protected_attributes.is_none());
    assert_eq!(result.target_reached, None);
    assert_eq!(result.quality_passed, None);
    assert_eq!(result.attributes_passed, None);
}

#[test]
fn target_miss_retains_candidate_and_independent_final_reports() {
    let source = sphere();
    let mut settings = options(79);
    settings.max_error = 0.;
    let result = derived::derive_quality_lod(&source, &settings).unwrap();
    assert!(!result.accepted);
    assert_eq!(result.status, QualityLodPipelineStatus::TargetNotReached);
    assert_eq!(result.target_reached, Some(false));
    assert_eq!(result.quality_passed, Some(true));
    assert_eq!(result.attributes_passed, Some(true));
    let candidate = &result.reduction.as_ref().unwrap().lod.mesh;
    assert_eq!(
        result.original_quality,
        Some(quality::inspect(candidate, Some(&source), &settings.limits.quality).unwrap())
    );
    assert_eq!(
        result.protected_attributes,
        Some(attribute_preservation::inspect(&source, candidate, &Default::default()).unwrap())
    );
}

#[test]
fn invalid_pipeline_options_reject_without_mutation() {
    let source = sphere();
    let before = source.clone();
    let edits: &[fn(&mut QualityLodPipelineOptions)] = &[
        |s| s.target_triangles = 0,
        |s| s.target_triangles = 81,
        |s| s.max_error = f32::NAN,
        |s| s.lod.method = LodMethod::Midpoint,
        |s| s.lod.attribute_weight = -1.,
        |s| s.lod.quality_limits = Some(s.limits.clone()),
        |s| s.limits.minimum_triangle_shape = Some(f64::NAN),
        |s| s.limits.max_evaluations = 0,
        |s| s.limits.quality.max_triangle_tests = 1,
    ];
    for edit in edits {
        let mut settings = options(80);
        edit(&mut settings);
        assert!(derived::derive_quality_lod(&source, &settings).is_err());
        assert_eq!(source, before);
        settings.triangle_repair = Some(Default::default());
        assert!(derived::derive_quality_lod(&source, &settings).is_err());
        assert_eq!(source, before);
    }
}

fn patch() -> PolyMesh {
    let mut m = PolyMesh::default();
    let p = [[-2., 0., 0.], [2., 0., 0.], [0., 0.25, 0.], [0., -1., 0.]];
    for (i, p) in p.into_iter().enumerate() {
        m.vertices.insert(VertexId(i as u64 + 1), p);
    }
    for (i, ring) in [[1, 2, 3], [2, 1, 4]].into_iter().enumerate() {
        let id = FaceId(i as u64 + 5);
        let vertices: Vec<_> = ring.into_iter().map(VertexId).collect();
        let uv: Vec<_> = vertices
            .iter()
            .map(|v| {
                let p = m.vertices[v];
                [p[0], p[1]]
            })
            .collect();
        m.game_attributes.uv1.insert(id, uv.clone());
        m.game_attributes.colors.insert(
            id,
            uv.iter()
                .map(|p| [p[0] / 8. + 0.5, p[1] / 8. + 0.5, 0.5, 1.])
                .collect(),
        );
        m.faces.insert(
            id,
            PolyFace {
                vertices,
                corner_uvs: uv,
                material: 0,
                quad_diagonal: None,
                shading: Default::default(),
                hole_starts: vec![],
                hole_names: vec![],
            },
        );
    }
    for (i, ring) in [[1, 2], [2, 3], [3, 1], [1, 4], [4, 2]]
        .into_iter()
        .enumerate()
    {
        m.edges.insert(
            EdgeId(i as u64 + 7),
            PolyEdge {
                vertices: ring.map(VertexId),
                seam: false,
                crease: 0.,
            },
        );
    }
    m.next_id = 12;
    m
}

#[test]
fn opt_in_flips_repair_at_original_triangle_count() {
    let source = patch();
    let mut settings = options(2);
    settings.limits.minimum_triangle_shape = None;
    settings.limits.minimum_triangle_angle_degrees = Some(10.);
    let legacy = derived::derive_quality_lod(&source, &settings).unwrap();
    assert_eq!(legacy.status, QualityLodPipelineStatus::RepairFailed);
    assert!(legacy.triangle_repair.is_none());
    let serialized = serde_json::to_value(&settings).unwrap();
    assert!(serialized.get("triangle_repair").is_none());
    assert_eq!(
        serde_json::from_value::<QualityLodPipelineOptions>(serialized).unwrap(),
        settings
    );
    settings.triangle_repair = Some(Default::default());
    let result = derived::derive_quality_lod(&source, &settings).unwrap();
    assert!(result.accepted, "{result:?}");
    let flip = result.triangle_repair.as_ref().unwrap();
    assert_eq!(flip.flips, 1);
    assert!(flip.success);
    assert_eq!(result.repair.lod.lod.mesh, flip.mesh);
    assert!(!result.repair.changed);
    let candidate = &result.reduction.as_ref().unwrap().lod.mesh;
    assert_eq!(
        result.original_quality,
        Some(quality::inspect(candidate, Some(&source), &settings.limits.quality).unwrap())
    );
    assert_eq!(
        result.protected_attributes,
        Some(attribute_preservation::inspect(&source, candidate, &Default::default()).unwrap())
    );
}

#[test]
fn bounded_flip_failure_still_runs_collapse_repair() {
    let source = patch();
    let mut settings = options(2);
    settings.limits.minimum_triangle_shape = None;
    settings.limits.minimum_triangle_angle_degrees = Some(40.);
    settings.triangle_repair = Some(derived::TriangleQualityRepairBudget {
        max_flips: 1,
        max_attempts: 256,
    });
    let result = derived::derive_quality_lod(&source, &settings).unwrap();
    let flip = result.triangle_repair.as_ref().unwrap();
    assert!(flip.changed);
    assert!(!flip.success);
    assert_eq!(flip.flips, 1);
    assert_eq!(result.repair.lod.lod.mesh, flip.mesh);
    assert_eq!(
        result.repair.initial_quality,
        quality::inspect(&flip.mesh, Some(&flip.mesh), &settings.limits.quality).unwrap()
    );
    assert_eq!(result.status, QualityLodPipelineStatus::RepairFailed);
}

#[test]
fn optional_flip_stage_keeps_noop_and_rejects_invalid_budgets() {
    let source = sphere();
    let mut settings = options(80);
    settings.triangle_repair = Some(Default::default());
    let result = derived::derive_quality_lod(&source, &settings).unwrap();
    assert!(result.accepted);
    assert!(!result.triangle_repair.unwrap().changed);
    assert_eq!(result.reduction.unwrap().lod.mesh, source);
    for budget in [
        derived::TriangleQualityRepairBudget {
            max_flips: 257,
            max_attempts: 0,
        },
        derived::TriangleQualityRepairBudget {
            max_flips: 0,
            max_attempts: 4097,
        },
    ] {
        settings.triangle_repair = Some(budget);
        assert!(derived::derive_quality_lod(&source, &settings).is_err());
    }
    assert!(
        serde_json::from_str::<derived::TriangleQualityRepairBudget>(r#"{"limits":{}}"#).is_err()
    );
    assert_eq!(
        serde_json::from_str::<derived::TriangleQualityRepairBudget>("{}").unwrap(),
        Default::default()
    );
}
