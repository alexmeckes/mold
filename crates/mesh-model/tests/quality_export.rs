use mesh_model::{
    game::{
        GameOperation, Surface,
        derived::{
            self, LodMethod, LodOptions, LodQualityLimits, QualityLodExportOptions,
            QualityLodPipelineOptions,
        },
        export,
    },
    *,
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
fn options() -> QualityLodExportOptions {
    QualityLodExportOptions {
        uv_quality: None,
        pipeline: QualityLodPipelineOptions {
            triangle_repair: None,
            target_triangles: 80,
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
        },
        export: export::Options::default(),
    }
}

#[test]
fn accepted_bytes_match_file_checker_and_preserve_source() {
    let source = sphere();
    let before = source.clone();
    let result = derived::export_quality_lod(&source, &options()).unwrap();
    assert!(result.pipeline.accepted);
    assert!(result.ready);
    assert!(result.export_fidelity.as_ref().unwrap().passed);
    assert_eq!(
        result.export_fidelity.as_ref().unwrap(),
        &export_checks::check_owned_glb_fidelity(
            result.bytes.as_ref().unwrap(),
            &result.pipeline.reduction.as_ref().unwrap().lod.mesh,
            &options().export,
        )
        .unwrap()
    );
    let bytes = result.bytes.as_ref().unwrap();
    assert_eq!(
        result.export_check,
        Some(export_checks::check_glb_bytes(bytes).unwrap())
    );
    assert_eq!(
        result.export_check.as_ref().unwrap()["counts"]["drawn_triangles"],
        80
    );
    assert_eq!(
        result.export_check.as_ref().unwrap()["counts"]["decoded_triangles"],
        80
    );
    let path = std::env::temp_dir().join(format!("mesh-quality-export-{}.glb", std::process::id()));
    std::fs::write(&path, bytes).unwrap();
    let file_report = export_checks::check_glb(&path).unwrap();
    std::fs::remove_file(path).unwrap();
    assert_eq!(result.export_check, Some(file_report));
    assert!(
        serde_json::to_value(&result)
            .unwrap()
            .get("bytes")
            .is_none()
    );
    assert_eq!(source, before);
}

#[test]
fn rejected_pipeline_skips_encoding_even_with_invalid_material() {
    let source = sphere();
    let before = source.clone();
    let mut settings = options();
    settings.pipeline.target_triangles = 79;
    settings.pipeline.max_error = 0.;
    settings.export.materials.insert(
        0,
        export::Material {
            alpha_cutoff: f32::NAN,
            ..Default::default()
        },
    );
    let result = derived::export_quality_lod(&source, &settings).unwrap();
    assert!(!result.pipeline.accepted);
    assert!(!result.ready);
    assert!(result.bytes.is_none());
    assert!(result.export_check.is_none());
    assert!(result.export_fidelity.is_none());
    assert!(result.pipeline.reduction.is_some());
    assert_eq!(source, before);
}

#[test]
fn invalid_export_parameters_and_nonzero_pivot_reject_without_mutation() {
    let source = sphere();
    let before = source.clone();
    let mut settings = options();
    settings.export.materials.insert(
        0,
        export::Material {
            alpha_cutoff: f32::NAN,
            ..Default::default()
        },
    );
    assert!(derived::export_quality_lod(&source, &settings).is_err());
    for pivot in [[1., 0., 0.], [f32::NAN, 0., 0.], [f32::INFINITY, 0., 0.]] {
        settings.export.pivot = pivot;
        assert!(derived::export_quality_lod(&source, &settings).is_err());
    }
    assert_eq!(source, before);
}

#[test]
fn malformed_glb_bytes_reject() {
    assert!(export_checks::check_glb_bytes(b"invalid glb").is_err());
    let mut bytes = export::glb(&sphere(), &export::Options::default()).unwrap();
    bytes.truncate(bytes.len() - 1);
    assert!(export_checks::check_glb_bytes(&bytes).is_err());
}
