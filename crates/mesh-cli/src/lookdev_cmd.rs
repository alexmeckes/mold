//! `mold lookdev <RENDER_OR_GLB> --reference <REF.png> [--palette-k 5] [--out-report <JSON>]` CLI subcommand.
//!
//! Compares a candidate render PNG (or a `.glb`/`.obj`/`.stl`/`.3mf` asset rendered via
//! `mesh_render`) against a 2D concept-art/turnaround reference PNG, returning deterministic
//! silhouette IoU, proportion similarity, luminance histogram similarity, color-palette
//! alignment, extracted `MaterialGraph` `ColorRamp` stops, and actionable art-direction feedback.

use crate::Result;
use mesh_model::import::{ImportOptions, import_bytes};
use mesh_render::{
    CameraOverride, CameraView, OverlayFlags, RenderOptions, RenderOverlayData, ShadingMode,
    render_materials_from_pbr, render_png, score_against_reference_with_k,
};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::time::Instant;

const LOOKDEV_USAGE: &str = "\
usage: mold lookdev <RENDER_OR_GLB> --reference <REF.png> [OPTIONS]
  --reference <REF.png>       Required 2D concept-art or turnaround reference PNG
  --palette-k <K>             Number of dominant swatches / ColorRamp stops 2..=12 (default: 5)
  --view <VIEW>               Camera preset when input is a 3D mesh (default: three_quarter)
  --size <PX>                 Render resolution when input is a 3D mesh (default: 384)
  --shading <MODE>            Shading when input is a 3D mesh: material|clay|normals|vcolor
  --out-report <REPORT.json>  Optional path to write structured LookdevAlignmentReport JSON";

fn write_parent_and_bytes(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, bytes)?;
    Ok(())
}

fn is_png_input(path: &Path, bytes: &[u8]) -> bool {
    const PNG_MAGIC: &[u8; 8] = b"\x89PNG\r\n\x1a\n";
    if bytes.starts_with(PNG_MAGIC) {
        return true;
    }
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("png"))
}

/// Run the `mold lookdev` CLI subcommand.
pub fn run_cli<I: Iterator<Item = String>>(mut args: I) -> Result<()> {
    let mut candidate_path: Option<PathBuf> = None;
    let mut reference_path: Option<PathBuf> = None;
    let mut out_report_path: Option<PathBuf> = None;
    let mut palette_k: usize = 5;
    let mut view_name = "three_quarter".to_owned();
    let mut render_size: u32 = 384;
    let mut explicit_shading: Option<ShadingMode> = None;

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--help" | "-h" => {
                println!("{LOOKDEV_USAGE}");
                return Ok(());
            }
            "--reference" if reference_path.is_none() => {
                reference_path = Some(PathBuf::from(args.next().ok_or(LOOKDEV_USAGE)?));
            }
            "--palette-k" => {
                let raw = args.next().ok_or(LOOKDEV_USAGE)?;
                palette_k = raw
                    .parse::<usize>()
                    .map_err(|_| format!("invalid --palette-k integer {raw:?}"))?;
            }
            "--view" => {
                view_name = args.next().ok_or(LOOKDEV_USAGE)?;
            }
            "--size" => {
                let raw = args.next().ok_or(LOOKDEV_USAGE)?;
                render_size = raw
                    .parse::<u32>()
                    .map_err(|_| format!("invalid --size integer {raw:?}"))?;
            }
            "--shading" => {
                let raw = args.next().ok_or(LOOKDEV_USAGE)?;
                explicit_shading = Some(ShadingMode::parse(&raw)?);
            }
            "--out-report" | "--report" if out_report_path.is_none() => {
                out_report_path = Some(PathBuf::from(args.next().ok_or(LOOKDEV_USAGE)?));
            }
            other if !other.starts_with('-') && candidate_path.is_none() => {
                candidate_path = Some(PathBuf::from(other));
            }
            _ => return Err(LOOKDEV_USAGE.into()),
        }
    }

    let candidate_path = candidate_path.ok_or(LOOKDEV_USAGE)?;
    let reference_path = reference_path.ok_or(LOOKDEV_USAGE)?;
    if !(2..=12).contains(&palette_k) {
        return Err(format!("--palette-k must be in 2..=12 (got {palette_k})").into());
    }

    let t0 = Instant::now();
    let candidate_raw = std::fs::read(&candidate_path)?;
    let reference_bytes = std::fs::read(&reference_path)?;

    let (candidate_png, candidate_kind) = if is_png_input(&candidate_path, &candidate_raw) {
        (candidate_raw, "png")
    } else {
        let hint = candidate_path.extension().and_then(|e| e.to_str());
        let imported = import_bytes(&candidate_raw, hint, &ImportOptions::default())?;
        let view = CameraView::parse(&view_name)?;
        let default_shading =
            if !imported.materials.is_empty() || !imported.embedded_textures.is_empty() {
                ShadingMode::Material
            } else {
                ShadingMode::Clay
            };
        let shading = explicit_shading.unwrap_or(default_shading);
        let render_mats = render_materials_from_pbr(&imported.materials);
        let opts = RenderOptions {
            view,
            size: render_size,
            wireframe: false,
            annotate: false,
            labels: false,
            shading,
            aa: true,
            ao: true,
            perspective: false,
            section_plane: None,
            materials: &render_mats,
            pbr_materials: &imported.materials,
            embedded_textures: &imported.embedded_textures,
            role_labels: &[],
            camera: CameraOverride::default(),
            overlays: OverlayFlags::default(),
            overlay_data: RenderOverlayData::default(),
        };
        let rendered = render_png(&imported.mesh, &opts)?;
        (rendered.png_bytes, "rendered_mesh")
    };

    let report = score_against_reference_with_k(&candidate_png, &reference_bytes, palette_k)
        .map_err(|e| format!("lookdev alignment failed: {e}"))?;

    if let Some(ref rep_path) = out_report_path {
        write_parent_and_bytes(rep_path, serde_json::to_string_pretty(&report)?.as_bytes())?;
    }

    let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let summary = json!({
        "ok": true,
        "candidate": candidate_path,
        "candidate_kind": candidate_kind,
        "reference": reference_path,
        "palette_k": palette_k,
        "report_path": out_report_path,
        "elapsed_ms": (elapsed_ms * 100.0).round() / 100.0,
        "lookdev_alignment": report,
    });
    println!("{}", serde_json::to_string_pretty(&summary)?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use mesh_model::{Operation, PolyMesh, Primitive, plan_and_evaluate};
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_test_dir(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("mold-lookdev-{tag}-{nanos}"));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn lookdev_cli_scores_glb_against_reference_png_and_writes_report() {
        let dir = temp_test_dir("cli-glb");
        let (_, mesh) = plan_and_evaluate(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box {
                size: [1.0, 0.8, 1.4],
            }),
        )
        .unwrap();
        let glb_bytes =
            mesh_model::game::export::glb(&mesh, &mesh_model::game::export::Options::default())
                .unwrap();
        let glb_path = dir.join("prop.glb");
        std::fs::write(&glb_path, &glb_bytes).unwrap();

        let ref_png = render_png(
            &mesh,
            &RenderOptions {
                view: CameraView::ThreeQuarter,
                size: 160,
                annotate: false,
                shading: ShadingMode::Clay,
                aa: true,
                ao: true,
                ..RenderOptions::default()
            },
        )
        .unwrap()
        .png_bytes;
        let ref_path = dir.join("reference.png");
        std::fs::write(&ref_path, &ref_png).unwrap();

        let report_path = dir.join("lookdev_report.json");
        run_cli(
            [
                glb_path.to_string_lossy().into_owned(),
                "--reference".into(),
                ref_path.to_string_lossy().into_owned(),
                "--palette-k".into(),
                "4".into(),
                "--size".into(),
                "160".into(),
                "--shading".into(),
                "clay".into(),
                "--out-report".into(),
                report_path.to_string_lossy().into_owned(),
            ]
            .into_iter(),
        )
        .unwrap();

        let report_json: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&report_path).unwrap()).unwrap();
        let score = report_json["overall_alignment_score"].as_f64().unwrap();
        assert!(
            score >= 90.0,
            "matching GLB vs its own reference should score >= 90.0, got {score}: {report_json}"
        );
        assert_eq!(
            report_json["reference_palette"]["color_ramp_stops"]
                .as_array()
                .map(Vec::len),
            Some(4)
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
