//! `mold remix <INPUT.glb|obj|stl|3mf> --out <OUT.moldpack|glb> ...` CLI subcommand.
//!
//! One-command asset ingest & game-ready remix pipeline supporting optional voxel shrinkwrap
//! repair, QEM simplification, 4-RoSy quad retopology, LSCM/smart UV unwrapping, CPU or WGSL
//! GPU high-to-low baking (`mesh_gpu::high_to_low_gpu::GpuHighToLowBaker`, never silently
//! falling back to CPU), voxel-heat auto-rigging, LOD chains, VHACD convex colliders, and
//! KTX2 BC7/BC1 `MOLDPAK1` or GLB export.

use crate::Result;
use mesh_model::character_skin::RigPreset;
use mesh_model::game::{
    PrebakedRemixTextures, RemixOptions, RemixTextureCompression, RemixUvMode, RemixedAsset,
    finalize_remix_asset, prepare_remix_low_poly,
};
use mesh_model::import::{ImportOptions, import_bytes};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::time::Instant;

const REMIX_USAGE: &str = "\
usage: mold remix <INPUT.glb|obj|stl|3mf> --out <OUT.moldpack|glb> [OPTIONS]
  --name <NAME>               Asset name (default: input file stem)
  --target-tris <N>           QEM target triangle count for LOD0 (>= 12)
  --quad-retopo               Run 4-RoSy quad-dominant retopology on LOD0
  --voxel-repair <R>          Voxel shrinkwrap repair grid resolution (12..=128)
  --uv <lscm|smart|preserve>  UV0 unwrap mode (default: lscm)
  --bake-res <N>              High-to-low bake resolution 64..=4096 (default: 256)
  --ao-samples <N>            Hemisphere AO ray samples 4..=64 (default: 16)
  --no-bake                   Skip high-to-low PBR map baking
  --use-gpu                   Run high-to-low normal/AO/height/thickness bake on WGSL GPU (no CPU fallback)
  --auto-rig <PRESET>         Auto-rig with voxel_heat: biped, hero_biped, spine_chain, hinge
  --lods <R1,R2,...>          Comma-separated decreasing LOD ratios in (0.05, 0.99), e.g. 0.5,0.25
  --vhacd                     Build clipped-mesh volumetric VHACD convex colliders
  --compress <bc7|bc1|none>   KTX2 texture compression for MOLDPAK1 (default: bc7)
  --report <REPORT.json>      Optional path to write structured RemixReport JSON";

fn encode_rgba_png(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header()?;
        writer.write_image_data(rgba)?;
    }
    Ok(out)
}

fn encode_gray_png(width: u32, height: u32, gray: &[u8]) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(png::ColorType::Grayscale);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header()?;
        writer.write_image_data(gray)?;
    }
    Ok(out)
}

/// Execute high-to-low normal, AO, height, and thickness baking via `mesh_gpu::GpuHighToLowBaker`.
/// Never silently falls back to CPU if no hardware GPU adapter is available.
pub(crate) fn bake_remix_maps_gpu(
    low_poly: &mesh_model::PolyMesh,
    high_poly: &mesh_model::PolyMesh,
    resolution: u32,
    ao_samples: u32,
) -> Result<PrebakedRemixTextures> {
    use mesh_gpu::GpuContext;
    use mesh_gpu::high_to_low_gpu::{GpuHighToLowBaker, HighToLowGpuOptions};

    let ctx = GpuContext::new().map_err(|e| format!("remix(--use-gpu) GPU unavailable: {e}"))?;
    let baker = GpuHighToLowBaker::new(&ctx)
        .map_err(|e| format!("remix(--use-gpu) GPU high-to-low pipeline error: {e}"))?;
    let gpu_opts = HighToLowGpuOptions {
        resolution,
        ao_samples,
        ..HighToLowGpuOptions::default()
    };
    let out = baker
        .bake(&ctx, low_poly, high_poly, &gpu_opts)
        .map_err(|e| format!("remix(--use-gpu) GPU high-to-low bake failed: {e}"))?;

    let total_px = (out.width as usize) * (out.height as usize);
    let coverage = if total_px > 0 {
        (out.rasterized_texels as f64 / total_px as f64) as f32
    } else {
        0.0
    };
    let mean_ao = if !out.ao_gray.is_empty() {
        let sum: u64 = out.ao_gray.iter().map(|&v| u64::from(v)).sum();
        (sum as f64 / (out.ao_gray.len() as f64 * 255.0)) as f32
    } else {
        1.0
    };

    Ok(PrebakedRemixTextures {
        resolution: out.width,
        normal_png: Some(encode_rgba_png(out.width, out.height, &out.normal_rgba)?),
        ao_png: Some(encode_gray_png(out.width, out.height, &out.ao_gray)?),
        curvature_png: None,
        height_png: Some(encode_gray_png(out.width, out.height, &out.height_gray)?),
        thickness_png: Some(encode_gray_png(out.width, out.height, &out.thickness_gray)?),
        coverage,
        mean_ao,
        hit_rate: if out.rasterized_texels > 0 { 1.0 } else { 0.0 },
    })
}

/// Shared CPU/GPU remix runner used by both `mold remix` CLI and MCP `bake_pbr_maps(action="remix_asset")`.
pub(crate) fn run_remix_pipeline(
    high_poly: &mesh_model::PolyMesh,
    options: &RemixOptions,
    use_gpu: bool,
) -> Result<(RemixedAsset, &'static str)> {
    let prepared = prepare_remix_low_poly(high_poly, options)?;
    let (prebaked, executor) = if use_gpu {
        if !options.bake_maps {
            return Err(
                "remix with use_gpu=true requires bake_maps=true (WGSL compute accelerates high-to-low baking)"
                    .into(),
            );
        }
        let gpu_maps = bake_remix_maps_gpu(
            &prepared.low_poly,
            high_poly,
            options.bake_resolution,
            options.bake_ao_samples,
        )?;
        (Some(gpu_maps), "wgpu_compute")
    } else {
        (None, "cpu")
    };
    let remixed = finalize_remix_asset(high_poly, prepared, options, prebaked)?;
    Ok((remixed, executor))
}

fn parse_rig_preset(raw: &str) -> Result<RigPreset> {
    match raw {
        "biped" => Ok(RigPreset::Biped),
        "hero_biped" => Ok(RigPreset::HeroBiped),
        "spine_chain" => Ok(RigPreset::SpineChain),
        "hinge" => Ok(RigPreset::Hinge),
        other => Err(format!(
            "invalid --auto-rig preset {other:?}; expected biped, hero_biped, spine_chain, or hinge"
        )
        .into()),
    }
}

fn parse_uv_mode(raw: &str) -> Result<RemixUvMode> {
    match raw {
        "lscm" => Ok(RemixUvMode::Lscm),
        "smart" => Ok(RemixUvMode::Smart),
        "preserve" => Ok(RemixUvMode::Preserve),
        other => {
            Err(format!("invalid --uv mode {other:?}; expected lscm, smart, or preserve").into())
        }
    }
}

fn parse_compression(raw: &str) -> Result<RemixTextureCompression> {
    match raw {
        "bc7" | "ktx2_bc7" => Ok(RemixTextureCompression::Ktx2Bc7),
        "bc1" | "ktx2_bc1" => Ok(RemixTextureCompression::Ktx2Bc1),
        "none" => Ok(RemixTextureCompression::None),
        other => {
            Err(format!("invalid --compress mode {other:?}; expected bc7, bc1, or none").into())
        }
    }
}

fn parse_lod_ratios(raw: &str) -> Result<Vec<f64>> {
    let mut out = Vec::new();
    for part in raw.split(',') {
        let trimmed = part.trim();
        if trimmed.is_empty() {
            continue;
        }
        let val: f64 = trimmed
            .parse()
            .map_err(|_| format!("invalid --lods float {trimmed:?}"))?;
        out.push(val);
    }
    if out.is_empty() {
        return Err("--lods requires at least one comma-separated ratio in (0.05, 0.99)".into());
    }
    Ok(out)
}

fn write_parent_and_bytes(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, bytes)?;
    Ok(())
}

/// Run the `mold remix` CLI subcommand.
pub fn run_cli<I: Iterator<Item = String>>(mut args: I) -> Result<()> {
    let mut input_path: Option<PathBuf> = None;
    let mut out_path: Option<PathBuf> = None;
    let mut report_path: Option<PathBuf> = None;
    let mut explicit_name: Option<String> = None;
    let mut options = RemixOptions::default();
    let mut use_gpu = false;

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--help" | "-h" => {
                println!("{REMIX_USAGE}");
                return Ok(());
            }
            "--out" if out_path.is_none() => {
                out_path = Some(PathBuf::from(args.next().ok_or(REMIX_USAGE)?));
            }
            "--report" if report_path.is_none() => {
                report_path = Some(PathBuf::from(args.next().ok_or(REMIX_USAGE)?));
            }
            "--name" if explicit_name.is_none() => {
                explicit_name = Some(args.next().ok_or(REMIX_USAGE)?);
            }
            "--target-tris" => {
                let raw = args.next().ok_or(REMIX_USAGE)?;
                options.target_triangles = Some(
                    raw.parse::<usize>()
                        .map_err(|_| format!("invalid --target-tris integer {raw:?}"))?,
                );
            }
            "--quad-retopo" => {
                options.quad_retopo = true;
            }
            "--voxel-repair" => {
                let raw = args.next().ok_or(REMIX_USAGE)?;
                options.repair_voxel_resolution = Some(
                    raw.parse::<usize>()
                        .map_err(|_| format!("invalid --voxel-repair integer {raw:?}"))?,
                );
            }
            "--uv" => {
                let raw = args.next().ok_or(REMIX_USAGE)?;
                options.uv_mode = parse_uv_mode(&raw)?;
            }
            "--bake-res" => {
                let raw = args.next().ok_or(REMIX_USAGE)?;
                options.bake_resolution = raw
                    .parse::<u32>()
                    .map_err(|_| format!("invalid --bake-res integer {raw:?}"))?;
                options.bake_maps = true;
            }
            "--ao-samples" => {
                let raw = args.next().ok_or(REMIX_USAGE)?;
                options.bake_ao_samples = raw
                    .parse::<u32>()
                    .map_err(|_| format!("invalid --ao-samples integer {raw:?}"))?;
            }
            "--no-bake" => {
                options.bake_maps = false;
            }
            "--use-gpu" => {
                use_gpu = true;
            }
            "--auto-rig" => {
                let raw = args.next().ok_or(REMIX_USAGE)?;
                options.auto_rig_preset = Some(parse_rig_preset(&raw)?);
            }
            "--lods" => {
                let raw = args.next().ok_or(REMIX_USAGE)?;
                options.lod_ratios = parse_lod_ratios(&raw)?;
            }
            "--vhacd" => {
                options.build_vhacd_colliders = true;
            }
            "--compress" => {
                let raw = args.next().ok_or(REMIX_USAGE)?;
                options.texture_compression = parse_compression(&raw)?;
            }
            other if !other.starts_with('-') && input_path.is_none() => {
                input_path = Some(PathBuf::from(other));
            }
            _ => return Err(REMIX_USAGE.into()),
        }
    }

    let input_path = input_path.ok_or(REMIX_USAGE)?;
    let out_path = out_path.ok_or(REMIX_USAGE)?;

    if let Some(name) = explicit_name {
        options.asset_name = name;
    } else if let Some(stem) = input_path.file_stem().and_then(|s| s.to_str())
        && !stem.is_empty()
    {
        options.asset_name = stem.to_owned();
    }

    let t0 = Instant::now();
    let input_bytes = std::fs::read(&input_path)?;
    let hint = input_path.extension().and_then(|e| e.to_str());
    let import_opts = ImportOptions {
        allow_self_intersections: options.repair_voxel_resolution.is_some(),
        ..ImportOptions::default()
    };
    let imported = import_bytes(&input_bytes, hint, &import_opts)?;
    let (remixed, executor) = run_remix_pipeline(&imported.mesh, &options, use_gpu)?;

    let out_is_glb = out_path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("glb"));
    let written_bytes = if out_is_glb {
        write_parent_and_bytes(&out_path, &remixed.glb_bytes)?;
        remixed.glb_bytes.len()
    } else {
        write_parent_and_bytes(&out_path, &remixed.moldpack_bytes)?;
        remixed.moldpack_bytes.len()
    };

    if let Some(ref rep_path) = report_path {
        write_parent_and_bytes(
            rep_path,
            serde_json::to_string_pretty(&remixed.report)?.as_bytes(),
        )?;
    }

    let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let summary = json!({
        "ok": true,
        "executor": executor,
        "input_path": input_path,
        "out_path": out_path,
        "out_format": if out_is_glb { "glb" } else { "moldpack" },
        "written_bytes": written_bytes,
        "report_path": report_path,
        "elapsed_ms": elapsed_ms,
        "report": remixed.report,
    });
    println!("{}", serde_json::to_string_pretty(&summary)?);
    Ok(())
}
