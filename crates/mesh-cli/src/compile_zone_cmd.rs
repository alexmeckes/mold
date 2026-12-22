//! `mold compile-zone <manifest.json> --out <zone.moldpack> [--report <report.json>]` CLI subcommand.

use crate::Result;
use mesh_model::game::{ZoneManifest, compile_zone};
use serde_json::json;
use std::path::PathBuf;

const COMPILE_ZONE_USAGE: &str = "\
usage: mold compile-zone <MANIFEST.json> --out <ZONE.moldpack> [--report <REPORT.json>] [--fail-on-validation]
       mold compile-zone --write-sample <MANIFEST.json>";

/// Run the `mold compile-zone` CLI subcommand.
pub fn run_cli<I: Iterator<Item = String>>(mut args: I) -> Result<()> {
    let mut manifest_path: Option<PathBuf> = None;
    let mut out_path: Option<PathBuf> = None;
    let mut report_path: Option<PathBuf> = None;
    let mut write_sample: Option<PathBuf> = None;
    let mut fail_on_validation = false;

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--help" | "-h" => {
                println!("{COMPILE_ZONE_USAGE}");
                return Ok(());
            }
            "--out" if out_path.is_none() => {
                out_path = Some(PathBuf::from(args.next().ok_or(COMPILE_ZONE_USAGE)?));
            }
            "--report" if report_path.is_none() => {
                report_path = Some(PathBuf::from(args.next().ok_or(COMPILE_ZONE_USAGE)?));
            }
            "--write-sample" if write_sample.is_none() => {
                write_sample = Some(PathBuf::from(args.next().ok_or(COMPILE_ZONE_USAGE)?));
            }
            "--fail-on-validation" if !fail_on_validation => {
                fail_on_validation = true;
            }
            other if !other.starts_with('-') && manifest_path.is_none() => {
                manifest_path = Some(PathBuf::from(other));
            }
            _ => return Err(COMPILE_ZONE_USAGE.into()),
        }
    }

    if let Some(sample_out) = write_sample {
        let sample = ZoneManifest::ribstone_reach_sample();
        if let Some(parent) = sample_out.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&sample_out, serde_json::to_string_pretty(&sample)?)?;
        println!(
            "{}",
            serde_json::to_string_pretty(&json!({
                "ok": true,
                "sample_manifest": sample_out,
                "zone_name": sample.name,
            }))?
        );
        return Ok(());
    }

    let manifest_path = manifest_path.ok_or(COMPILE_ZONE_USAGE)?;
    let out_path = out_path.ok_or(COMPILE_ZONE_USAGE)?;

    let raw = std::fs::read_to_string(&manifest_path)?;
    let manifest: ZoneManifest = serde_json::from_str(&raw)?;
    let compiled = compile_zone(&manifest)?;

    if let Some(parent) = out_path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(&out_path, &compiled.pack_bytes)?;

    if let Some(ref rep_path) = report_path {
        if let Some(parent) = rep_path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(rep_path, serde_json::to_string_pretty(&compiled.report)?)?;
    }

    let summary = json!({
        "ok": compiled.report.validation.passed || !fail_on_validation,
        "zone_name": compiled.report.zone_name,
        "pack_path": out_path,
        "report_path": report_path,
        "pack_bytes": compiled.report.pack_bytes_len,
        "pack_flags": compiled.report.pack_flags,
        "asset_count": compiled.report.asset_count,
        "scene_instance_count": compiled.report.scene_instance_count,
        "bvh_triangles": compiled.report.bvh_triangles,
        "navmesh_polys": compiled.report.navmesh_polys,
        "off_mesh_link_count": compiled.report.off_mesh_link_count,
        "compressed_texture_count": compiled.report.compressed_texture_count,
        "validation_passed": compiled.report.validation.passed,
        "validation_errors": compiled.report.validation.errors,
    });
    println!("{}", serde_json::to_string_pretty(&summary)?);

    if fail_on_validation && !compiled.report.validation.passed {
        return Err(format!(
            "zone '{}' failed Stage-A spatial validation: {}",
            compiled.report.zone_name,
            compiled.report.validation.errors.join("; ")
        )
        .into());
    }
    Ok(())
}
