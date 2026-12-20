use mesh_model::{
    game::{
        GameOperation, Surface,
        derived::{
            self, LodMethod, LodOptions, LodQualityLimits, QualityLodExportFailure,
            QualityLodExportOptions, QualityLodPipelineOptions,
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

use serde_json::Value;
fn unpack(bytes: &[u8]) -> (Value, Vec<u8>) {
    let n = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    (
        serde_json::from_slice(&bytes[20..20 + n]).unwrap(),
        bytes[28 + n..].to_vec(),
    )
}
fn pack(doc: &Value, binary: &[u8]) -> Vec<u8> {
    let mut text = serde_json::to_vec(doc).unwrap();
    while !text.len().is_multiple_of(4) {
        text.push(b' ');
    }
    let mut out = b"glTF".to_vec();
    out.extend(2u32.to_le_bytes());
    out.extend(((28 + text.len() + binary.len()) as u32).to_le_bytes());
    out.extend((text.len() as u32).to_le_bytes());
    out.extend(0x4e4f534au32.to_le_bytes());
    out.extend(text);
    out.extend((binary.len() as u32).to_le_bytes());
    out.extend(0x004e4942u32.to_le_bytes());
    out.extend(binary);
    out
}

fn textured_options() -> (QualityLodExportOptions, export::EmbeddedTextures) {
    let mut settings = options();
    settings.export.materials.insert(
        0,
        export::Material {
            base_color_texture: Some(export::TextureReference {
                uri: "albedo.png".into(),
                tex_coord: 0,
            }),
            ..Default::default()
        },
    );
    let mut png = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut png, 1, 1);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder
            .write_header()
            .unwrap()
            .write_image_data(&[128, 128, 255, 255])
            .unwrap();
    }
    (settings, [("albedo.png".into(), png)].into_iter().collect())
}

#[test]
fn saved_raw_and_png_bytes_match_prewrite_reports_without_mutation() {
    let source = sphere();
    let before = source.clone();
    for (index, (settings, textures)) in [(options(), Default::default()), textured_options()]
        .into_iter()
        .enumerate()
    {
        let exported =
            derived::export_quality_lod_with_textures(&source, &settings, &textures).unwrap();
        assert!(exported.ready);
        let directory = std::env::temp_dir().join(format!(
            "quality-export-verify-{}-{index}",
            std::process::id()
        ));
        std::fs::create_dir(&directory).unwrap();
        let path = directory.join("saved.glb");
        std::fs::write(&path, exported.bytes.as_ref().unwrap()).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        std::fs::remove_dir_all(directory).unwrap();
        let verified =
            derived::verify_quality_lod_export(&source, &settings, &bytes, &textures).unwrap();
        assert!(verified.verified);
        assert!(verified.export_failures.is_empty());
        assert_eq!(verified.pipeline, exported.pipeline);
        assert_eq!(verified.export_check, exported.export_check);
        assert_eq!(verified.export_fidelity, exported.export_fidelity);
        assert!(
            serde_json::to_value(&verified)
                .unwrap()
                .get("bytes")
                .is_none()
        );
    }
    assert_eq!(source, before);
}

#[test]
fn supplied_uv_and_png_corruption_fails_fidelity_after_geometry_passes() {
    let source = sphere();
    let before = source.clone();
    let (settings, textures) = textured_options();
    let exported =
        derived::export_quality_lod_with_textures(&source, &settings, &textures).unwrap();
    let (doc, binary) = unpack(exported.bytes.as_ref().unwrap());
    let uv = doc["meshes"][0]["primitives"][0]["attributes"]["TEXCOORD_0"]
        .as_u64()
        .unwrap() as usize;
    let uv_view = doc["accessors"][uv]["bufferView"].as_u64().unwrap() as usize;
    let image_view = doc["images"][0]["bufferView"].as_u64().unwrap() as usize;
    for (view, delta) in [(uv_view, 0), (image_view, 20)] {
        let offset = doc["bufferViews"][view]["byteOffset"].as_u64().unwrap() as usize + delta;
        let mut changed = binary.clone();
        changed[offset] ^= 1;
        let bytes = pack(&doc, &changed);
        assert_eq!(export_checks::check_glb_bytes(&bytes).unwrap()["ok"], true);
        let verified =
            derived::verify_quality_lod_export(&source, &settings, &bytes, &textures).unwrap();
        assert!(!verified.verified);
        assert_eq!(
            verified.export_failures,
            vec![QualityLodExportFailure::AttributeFidelity]
        );
        assert!(!verified.export_fidelity.unwrap().passed);
    }
    assert_eq!(source, before);
}

#[test]
fn wrong_target_rejection_malformed_bytes_and_pivot_preserve_source() {
    let source = sphere();
    let before = source.clone();
    let bytes = derived::export_quality_lod(&source, &options())
        .unwrap()
        .bytes
        .unwrap();
    let mut settings = options();
    settings.pipeline.target_triangles = 78;
    let wrong = derived::verify_quality_lod_export(&source, &settings, &bytes, &Default::default())
        .unwrap();
    assert!(wrong.pipeline.accepted);
    assert!(!wrong.verified);
    assert!(
        wrong
            .export_failures
            .contains(&QualityLodExportFailure::DrawnTriangleCount)
    );
    assert!(
        wrong
            .export_failures
            .contains(&QualityLodExportFailure::DecodedTriangleCount)
    );
    settings.pipeline.target_triangles = 79;
    settings.pipeline.max_error = 0.;
    settings.export.materials.insert(
        0,
        export::Material {
            alpha_cutoff: f32::NAN,
            ..Default::default()
        },
    );
    let rejected =
        derived::verify_quality_lod_export(&source, &settings, b"invalid", &Default::default())
            .unwrap();
    assert!(!rejected.pipeline.accepted);
    assert!(!rejected.verified);
    assert!(rejected.export_check.is_none());
    assert!(rejected.export_fidelity.is_none());
    assert!(rejected.export_failures.is_empty());
    settings = options();
    assert!(
        derived::verify_quality_lod_export(&source, &settings, b"invalid", &Default::default())
            .is_err()
    );
    for pivot in [[1., 0., 0.], [f32::NAN, 0., 0.], [f32::INFINITY, 0., 0.]] {
        settings.export.pivot = pivot;
        assert!(
            derived::verify_quality_lod_export(&source, &settings, &bytes, &Default::default())
                .is_err()
        );
    }
    assert_eq!(source, before);
}

#[test]
fn invalid_expected_material_settings_are_errors() {
    let source = sphere();
    let bytes = derived::export_quality_lod(&source, &options())
        .unwrap()
        .bytes
        .unwrap();
    for material in [
        export::Material {
            alpha_cutoff: f32::NAN,
            ..Default::default()
        },
        export::Material {
            base_color: [f32::NAN, 1., 1., 1.],
            ..Default::default()
        },
        export::Material {
            base_color_texture: Some(export::TextureReference {
                uri: "albedo.png".into(),
                tex_coord: 1,
            }),
            ..Default::default()
        },
    ] {
        let mut settings = options();
        settings.export.materials.insert(0, material);
        assert!(
            derived::verify_quality_lod_export(&source, &settings, &bytes, &Default::default())
                .is_err()
        );
    }
}
