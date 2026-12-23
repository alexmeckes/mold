//! `mold refine <INPUT_GLB> --reference <REF.png> --out <OUT_GLB> [--max-iters N] [--target-score F] [--gpu]`
//! CLI subcommand.
//!
//! Runs closed-loop iterative lookdev & gameplay readability refinement against a 2D reference
//! PNG, exporting the best monotonic GLB candidate and emitting a structured JSON audit trail.
//! When `--gpu` is passed, renders candidates via `mesh_gpu::pbr_renderer::GpuPbrRenderer` with
//! strictly zero silent GPU→CPU fallback.

use crate::Result;
use mesh_model::game::export::{Material, Options as ExportOptions, glb_with_textures_named};
use mesh_model::import::{ImportOptions, import_bytes};
use mesh_render::{
    CameraView, RefineConfig, RenderError, run_lookdev_refine, run_lookdev_refine_with_renderer,
};
use serde_json::json;
use std::collections::BTreeMap;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::time::Instant;

const REFINE_USAGE: &str = "\
usage: mold refine <INPUT_GLB> --reference <REF.png> --out <OUT_GLB> [OPTIONS]
  --reference <REF.png>       Required 2D concept-art or reference PNG
  --out <OUT.glb>             Required output path for the refined GLB asset
  --max-iters <N>             Maximum bounded refinement iterations 1..=16 (default: 6)
  --target-score <F>          Early-exit composite target score 0..=100 (default: 85.0)
  --size <PX>                 Render resolution per iteration 64..=512 (default: 192)
  --view <VIEW>               Camera preset (default: three_quarter)
  --palette-k <K>             Dominant swatch count 2..=12 (default: 5)
  --gpu                       Render candidates with WGSL GpuPbrRenderer (zero CPU fallback)
  --out-report <REPORT.json>  Optional path to write structured RefineReport JSON";

fn write_parent_and_bytes(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, bytes)?;
    Ok(())
}

fn decode_png_to_gpu_texture(png_bytes: &[u8]) -> Option<mesh_gpu::pbr_renderer::GpuTexture2d> {
    let mut decoder = png::Decoder::new(Cursor::new(png_bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().ok()?;
    let buf_len = reader.output_buffer_size()?;
    let mut buf = vec![0u8; buf_len];
    let info = reader.next_frame(&mut buf).ok()?;
    let raw = &buf[..info.buffer_size()];
    let mut rgba = Vec::with_capacity((info.width as usize) * (info.height as usize) * 4);
    match info.color_type {
        png::ColorType::Rgba => rgba.extend_from_slice(raw),
        png::ColorType::Rgb => {
            for px in raw.as_chunks::<3>().0 {
                rgba.extend_from_slice(&[px[0], px[1], px[2], 255]);
            }
        }
        png::ColorType::Grayscale => {
            for &g in raw {
                rgba.extend_from_slice(&[g, g, g, 255]);
            }
        }
        png::ColorType::GrayscaleAlpha => {
            for px in raw.as_chunks::<2>().0 {
                rgba.extend_from_slice(&[px[0], px[0], px[0], px[1]]);
            }
        }
        _ => return None,
    }
    Some(mesh_gpu::pbr_renderer::GpuTexture2d {
        width: info.width,
        height: info.height,
        rgba,
    })
}

fn view_angles(view: CameraView) -> (f32, f32) {
    match view {
        CameraView::Front => (0.0, 0.0),
        CameraView::Back => (180.0, 0.0),
        CameraView::Left => (-90.0, 0.0),
        CameraView::Right => (90.0, 0.0),
        CameraView::Top => (0.0, 82.0),
        CameraView::Bottom => (0.0, -82.0),
        _ => (36.0, 24.0),
    }
}

fn build_gpu_pbr_options(
    materials: &BTreeMap<u32, Material>,
    embedded_textures: &BTreeMap<String, Vec<u8>>,
    config: &RefineConfig,
) -> std::result::Result<mesh_gpu::pbr_renderer::GpuPbrOptions, RenderError> {
    let view = CameraView::parse(&config.view)?;
    let (azimuth_deg, elevation_deg) = view_angles(view);
    let mut gpu_mats = BTreeMap::new();
    for (&slot, mat) in materials {
        let lookup = |uri: Option<&str>| -> Option<mesh_gpu::pbr_renderer::GpuTexture2d> {
            let key = uri?;
            let bytes = embedded_textures.get(key)?;
            decode_png_to_gpu_texture(bytes)
        };
        gpu_mats.insert(
            slot,
            mesh_gpu::pbr_renderer::GpuPbrMaterial {
                base_color: mat.base_color,
                metallic: mat.metallic,
                roughness: mat.roughness,
                normal_scale: mat.normal_scale.unwrap_or(1.0),
                albedo_map: lookup(mat.base_color_texture.as_ref().map(|r| r.uri.as_str())),
                normal_map: lookup(mat.normal_texture.as_ref().map(|r| r.uri.as_str())),
                metallic_roughness_map: lookup(
                    mat.metallic_roughness_texture
                        .as_ref()
                        .map(|r| r.uri.as_str()),
                ),
                ao_map: lookup(mat.occlusion_texture.as_ref().map(|r| r.uri.as_str())),
            },
        );
    }
    Ok(mesh_gpu::pbr_renderer::GpuPbrOptions {
        width: config.render_size,
        height: config.render_size,
        azimuth_deg,
        elevation_deg,
        materials: gpu_mats,
        ..mesh_gpu::pbr_renderer::GpuPbrOptions::default()
    })
}

/// Run the `mold refine` CLI subcommand.
pub fn run_cli<I: Iterator<Item = String>>(mut args: I) -> Result<()> {
    let mut input_path: Option<PathBuf> = None;
    let mut reference_path: Option<PathBuf> = None;
    let mut out_path: Option<PathBuf> = None;
    let mut out_report_path: Option<PathBuf> = None;
    let mut config = RefineConfig::default();
    let mut use_gpu = false;

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--help" | "-h" => {
                println!("{REFINE_USAGE}");
                return Ok(());
            }
            "--reference" if reference_path.is_none() => {
                reference_path = Some(PathBuf::from(args.next().ok_or(REFINE_USAGE)?));
            }
            "--out" if out_path.is_none() => {
                out_path = Some(PathBuf::from(args.next().ok_or(REFINE_USAGE)?));
            }
            "--out-report" | "--report" if out_report_path.is_none() => {
                out_report_path = Some(PathBuf::from(args.next().ok_or(REFINE_USAGE)?));
            }
            "--max-iters" => {
                let raw = args.next().ok_or(REFINE_USAGE)?;
                config.max_iters = raw
                    .parse::<usize>()
                    .map_err(|_| format!("invalid --max-iters integer {raw:?}"))?;
            }
            "--target-score" => {
                let raw = args.next().ok_or(REFINE_USAGE)?;
                config.target_score = raw
                    .parse::<f32>()
                    .map_err(|_| format!("invalid --target-score float {raw:?}"))?;
            }
            "--size" => {
                let raw = args.next().ok_or(REFINE_USAGE)?;
                config.render_size = raw
                    .parse::<u32>()
                    .map_err(|_| format!("invalid --size integer {raw:?}"))?;
            }
            "--view" => {
                config.view = args.next().ok_or(REFINE_USAGE)?;
            }
            "--palette-k" => {
                let raw = args.next().ok_or(REFINE_USAGE)?;
                config.palette_k = raw
                    .parse::<usize>()
                    .map_err(|_| format!("invalid --palette-k integer {raw:?}"))?;
            }
            "--gpu" => {
                use_gpu = true;
            }
            other if !other.starts_with('-') && input_path.is_none() => {
                input_path = Some(PathBuf::from(other));
            }
            _ => return Err(REFINE_USAGE.into()),
        }
    }

    let input_path = input_path.ok_or(REFINE_USAGE)?;
    let reference_path = reference_path.ok_or(REFINE_USAGE)?;
    let out_path = out_path.ok_or(REFINE_USAGE)?;

    let t0 = Instant::now();
    let input_bytes = std::fs::read(&input_path)?;
    let reference_bytes = std::fs::read(&reference_path)?;
    let hint = input_path.extension().and_then(|e| e.to_str());
    let imported = import_bytes(&input_bytes, hint, &ImportOptions::default())?;

    let (refined, executor) = if use_gpu {
        let ctx = mesh_gpu::GpuContext::new()
            .map_err(|e| format!("refine(--gpu) GPU unavailable (no CPU fallback): {e}"))?;
        let renderer = mesh_gpu::pbr_renderer::GpuPbrRenderer::new(&ctx)
            .map_err(|e| format!("refine(--gpu) PBR pipeline creation failed: {e}"))?;
        let out = run_lookdev_refine_with_renderer(
            &imported.mesh,
            &imported.materials,
            &imported.embedded_textures,
            &reference_bytes,
            &config,
            |mesh, mats, textures, cfg| {
                let gpu_opts = build_gpu_pbr_options(mats, textures, cfg)?;
                let rendered = renderer
                    .render(&ctx, mesh, &gpu_opts)
                    .map_err(|e| RenderError::InvalidArgument(format!("GPU PBR render: {e}")))?;
                Ok(rendered.png_bytes)
            },
        )?;
        (out, "wgpu_pbr")
    } else {
        let out = run_lookdev_refine(
            &imported.mesh,
            &imported.materials,
            &imported.embedded_textures,
            &reference_bytes,
            &config,
        )?;
        (out, "cpu_rasterizer")
    };

    let asset_name = out_path
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty() && s.len() <= 128)
        .unwrap_or("refined_asset");
    let export_opts = ExportOptions {
        materials: refined.materials.clone(),
        pivot: [0.0, 0.0, 0.0],
    };
    let glb_bytes = glb_with_textures_named(
        &refined.mesh,
        &export_opts,
        &refined.embedded_textures,
        asset_name,
    )?;
    write_parent_and_bytes(&out_path, &glb_bytes)?;

    if let Some(ref rep_path) = out_report_path {
        write_parent_and_bytes(
            rep_path,
            serde_json::to_string_pretty(&refined.report)?.as_bytes(),
        )?;
    }

    let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let summary = json!({
        "ok": true,
        "executor": executor,
        "input": input_path,
        "reference": reference_path,
        "out": out_path,
        "out_bytes": glb_bytes.len(),
        "report_path": out_report_path,
        "elapsed_ms": (elapsed_ms * 100.0).round() / 100.0,
        "refine_report": refined.report,
    });
    println!("{}", serde_json::to_string_pretty(&summary)?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use mesh_model::{Operation, PolyMesh, Primitive, plan_and_evaluate};
    use mesh_render::{
        CameraOverride, OverlayFlags, RenderOptions, RenderOverlayData, ShadingMode,
        render_materials_from_pbr, render_png,
    };
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_test_dir(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("mold-refine-{tag}-{nanos}"));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn refine_cli_improves_glb_against_reference_and_writes_output_and_report() {
        let dir = temp_test_dir("cli-glb");
        let (_, target_mesh) = plan_and_evaluate(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box {
                size: [0.8, 0.8, 2.0],
            }),
        )
        .unwrap();
        let mut target_mats = BTreeMap::new();
        target_mats.insert(
            0,
            Material {
                name: Some("gold".into()),
                base_color: [0.85, 0.62, 0.18, 1.0],
                metallic: 0.4,
                roughness: 0.35,
                ..Material::default()
            },
        );
        let render_mats = render_materials_from_pbr(&target_mats);
        let ref_png = render_png(
            &target_mesh,
            &RenderOptions {
                view: CameraView::Front,
                size: 144,
                annotate: false,
                shading: ShadingMode::Material,
                materials: &render_mats,
                pbr_materials: &target_mats,
                camera: CameraOverride::default(),
                overlays: OverlayFlags::default(),
                overlay_data: RenderOverlayData::default(),
                ..RenderOptions::default()
            },
        )
        .unwrap()
        .png_bytes;
        let ref_path = dir.join("reference.png");
        std::fs::write(&ref_path, &ref_png).unwrap();

        let (_, start_mesh) = plan_and_evaluate(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box {
                size: [1.6, 1.6, 0.7],
            }),
        )
        .unwrap();
        let mut start_mats = BTreeMap::new();
        start_mats.insert(
            0,
            Material {
                name: Some("slate".into()),
                base_color: [0.22, 0.28, 0.62, 1.0],
                metallic: 0.0,
                roughness: 0.88,
                ..Material::default()
            },
        );
        let start_glb = mesh_model::game::export::glb(
            &start_mesh,
            &ExportOptions {
                materials: start_mats,
                pivot: [0.0, 0.0, 0.0],
            },
        )
        .unwrap();
        let in_path = dir.join("input.glb");
        let out_path = dir.join("refined.glb");
        let report_path = dir.join("refine_report.json");
        std::fs::write(&in_path, &start_glb).unwrap();

        run_cli(
            [
                in_path.to_string_lossy().into_owned(),
                "--reference".into(),
                ref_path.to_string_lossy().into_owned(),
                "--out".into(),
                out_path.to_string_lossy().into_owned(),
                "--max-iters".into(),
                "4".into(),
                "--target-score".into(),
                "92.0".into(),
                "--size".into(),
                "144".into(),
                "--view".into(),
                "front".into(),
                "--out-report".into(),
                report_path.to_string_lossy().into_owned(),
            ]
            .into_iter(),
        )
        .unwrap();

        let out_bytes = std::fs::read(&out_path).unwrap();
        assert!(out_bytes.starts_with(b"glTF"));
        let report: mesh_render::RefineReport =
            serde_json::from_slice(&std::fs::read(&report_path).unwrap()).unwrap();
        assert!(
            report.final_score > report.initial_score,
            "expected refined GLB to improve score: {} -> {}",
            report.initial_score,
            report.final_score
        );

        // Also exercise the `--gpu` path: succeeds via WGSL GpuPbrRenderer on hardware GPU,
        // or returns an explicit GPU-unavailable error with zero silent fallback.
        let out_gpu = dir.join("refined_gpu.glb");
        let gpu_res = run_cli(
            [
                in_path.to_string_lossy().into_owned(),
                "--reference".into(),
                ref_path.to_string_lossy().into_owned(),
                "--out".into(),
                out_gpu.to_string_lossy().into_owned(),
                "--max-iters".into(),
                "2".into(),
                "--size".into(),
                "128".into(),
                "--view".into(),
                "front".into(),
                "--gpu".into(),
            ]
            .into_iter(),
        );
        match gpu_res {
            Ok(()) => {
                assert!(std::fs::read(&out_gpu).unwrap().starts_with(b"glTF"));
            }
            Err(err) => {
                assert!(
                    err.to_string().contains("GPU unavailable"),
                    "expected explicit GPU unavailable error, got: {err}"
                );
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
