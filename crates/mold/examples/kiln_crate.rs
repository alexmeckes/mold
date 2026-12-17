#![forbid(unsafe_code)]
//! Procedural sci-fi crate example demonstrating Mold's direct Kiln engine-asset pipeline.
//!
//! Run with:
//! `cargo run -p mold --example kiln_crate -- [optional/output/kiln_crate.glb]`

use mold::prelude::*;
use std::env;

fn main() -> Result<()> {
    let top_recess = Model::box_solid([1.2, 0.8, 0.4])?.translate([0.0, 0.0, 1.25])?;

    let crate_model = Model::sketch_extrude(
        ProfileShape::RoundedRectangle {
            center: [0.0, 0.0],
            size: [2.0, 1.6],
            radius: 0.2,
            segments: 4,
        },
        vec![],
        1.2,
    )?
    .chamfer_outer_caps(0.1)?
    .boolean_diff(&top_recess)?
    .assign_material_all(
        "hull_armor",
        PbrMaterial::new("hull_armor", [0.22, 0.26, 0.30, 1.0])
            .metallic(0.85)
            .roughness(0.35),
    )?
    .assign_material_by_normal(
        "emissive_trim",
        [1.0, 0.0, 0.0],
        0.99,
        PbrMaterial::new("emissive_trim", [0.10, 0.85, 1.0, 1.0])
            .metallic(0.0)
            .roughness(0.20)
            .emissive([0.10, 0.70, 1.0]),
    )?
    .smart_uv_unwrap(SmartUvOptions::default())?
    .generate_lods(&[0.5, 0.25], LodMethod::Qem)?
    .fit_collision(AutoCollisionMode::ConvexHull, 1, 32, "kiln_crate")?;

    let asset = crate_model.to_engine_asset("kiln_crate")?;

    println!("Asset: {}", asset.name);
    println!("  Materials ({}):", asset.materials.len());
    for (idx, mat) in asset.materials.iter().enumerate() {
        println!(
            "    [{idx}] {} (metallic={:.2}, roughness={:.2}, emissive={:?})",
            mat.name.as_deref().unwrap_or("<unnamed>"),
            mat.metallic,
            mat.roughness,
            mat.emissive_factor
        );
    }
    println!(
        "  LOD0: {} verts, {} tris, {} submeshes, bounds={:?}",
        asset.lod0.positions.len(),
        asset.lod0.triangle_count,
        asset.lod0.submeshes.len(),
        asset.lod0.bounds
    );
    for lod in &asset.lods {
        println!(
            "  LOD{}: {} verts, {} tris, max_dist_err={:.4}, max_norm_err={:.2} deg",
            lod.lod_level,
            lod.positions.len(),
            lod.triangle_count,
            lod.max_distance_error,
            lod.max_normal_error_deg
        );
    }
    if let Some(uv) = &asset.uv_report {
        println!(
            "  UVs: {} charts, {} seams, utilization={:.1}%, overlaps={}, out_of_tile={}",
            uv.chart_count,
            uv.seam_edge_count,
            uv.utilization * 100.0,
            uv.overlap_count,
            uv.out_of_tile_count
        );
    }
    println!(
        "  Colliders ({}, containment={:.1}%):",
        asset.colliders.len(),
        asset.collider_containment.unwrap_or(0.0) * 100.0
    );
    for col in &asset.colliders {
        println!(
            "    {} ({}): {} verts, {} tris",
            col.name,
            col.kind,
            col.positions.len(),
            col.indices.len() / 3
        );
    }

    if let Some(path) = env::args().nth(1) {
        let written = asset.write_glb(&path)?;
        println!("Wrote GLB bundle ({written} bytes) to {path}");
    }

    Ok(())
}
