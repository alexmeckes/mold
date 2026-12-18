#![forbid(unsafe_code)]
//! Complete **Kiln / Primitive** game-engine asset pack demo built in pure Rust (`crates/mold`)
//! with zero MCP/JSON overhead:
//!
//! 1. `guardian.glb` — Subdivided sculpted biped character (`SkinnedEngineAsset`: 13 bones,
//!    2 procedural looping clips, 1 dense morph target, 1:1 GPU `joints`/`weights` buffers).
//! 2. `rune_monolith.glb` — Beveled tapered monolith (`EngineAsset`: 256px `WeatheredStone` +
//!    `Snow` top-coat + 2 projected 3D PBR decals + QEM `LOD0..LOD2` + convex `UCX_` collider).
//! 3. `relic_pedestal_atlas.glb` — 3-part clearance-checked `Assembly` baked into a
//!    single-draw-call merged `.glb` (1 mesh, 1 primitive, 1 material, 4 embedded 256px PNGs).
//! 4. `manifest.json` — Clean Kiln JSON asset manifest summarizing all 3 exported assets.
//!
//! Run with:
//! `cargo run --locked --release -p mold --example primitive_pack -- [optional/output/dir]`

use mold::prelude::*;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    env, fs,
    path::{Path, PathBuf},
    time::Instant,
};

struct GuardianStage {
    skinned: SkinnedEngineAsset,
    glb_bytes: Vec<u8>,
    elapsed_ms: f64,
}

struct MonolithStage {
    asset: EngineAsset,
    glb_bytes: Vec<u8>,
    elapsed_ms: f64,
}

struct PedestalStage {
    report: AssemblyAtlasReport,
    clearance_pairs: usize,
    all_clear: bool,
    elapsed_ms: f64,
}

fn parse_glb_json(glb_bytes: &[u8]) -> Result<Value> {
    if glb_bytes.len() < 20 || &glb_bytes[0..4] != b"glTF" {
        return Err(MoldError::InvalidArgument(
            "GLB buffer missing valid glTF magic header".into(),
        ));
    }
    let json_len = u32::from_le_bytes(glb_bytes[12..16].try_into().unwrap()) as usize;
    if 20 + json_len > glb_bytes.len() {
        return Err(MoldError::InvalidArgument(
            "GLB JSON chunk exceeds buffer bounds".into(),
        ));
    }
    serde_json::from_slice(&glb_bytes[20..20 + json_len])
        .map_err(|e| MoldError::InvalidArgument(format!("failed to parse GLB JSON chunk: {e}")))
}

fn build_guardian(out_dir: &Path) -> Result<GuardianStage> {
    let start = Instant::now();

    let mut guardian = Model::box_solid([1.2, 0.8, 2.0])?
        .subdivide(2)?
        .sculpt_noise(
            SculptNoiseKind::RockFacet,
            0.02,
            2.0,
            3,
            25,
            Some(SculptSymmetry::X),
        )?
        .auto_smooth(45.0)?
        .assign_material_all(
            "guardian_armor",
            PbrMaterial::new("guardian_armor", [0.24, 0.31, 0.39, 1.0])
                .metallic(0.72)
                .roughness(0.36),
        )?
        .auto_rig_preset(RigPreset::Biped, None, AutoSkinOptions::default())?;

    guardian
        .add_procedural_clip(AnimationPreset::IdleBreathe, 2.0, 0.9, None)?
        .add_procedural_clip(AnimationPreset::WalkCycle, 1.2, 0.7, None)?
        .add_procedural_morph_target(MorphPreset::Inflate, "power_swell", 0.25)?;

    let skinned = guardian.to_skinned_engine_asset("guardian")?;
    assert_eq!(skinned.bones.len(), 13);
    assert_eq!(skinned.joints.len(), skinned.asset.lod0.positions.len());
    assert_eq!(skinned.weights.len(), skinned.asset.lod0.positions.len());
    assert_eq!(skinned.morph_targets.len(), 1);
    assert_eq!(skinned.clips.len(), 2);

    let glb_bytes = guardian.to_skinned_glb_bytes()?;
    let verified = mesh_model::character_skin::verify_skinned_glb(&glb_bytes)?;
    assert_eq!(verified.joint_count, skinned.bones.len());
    assert_eq!(verified.animation_count, skinned.clips.len());
    assert!(verified.vertex_count > 0);

    fs::write(out_dir.join("guardian.glb"), &glb_bytes)?;
    let elapsed_ms = start.elapsed().as_secs_f64() * 1_000.0;

    Ok(GuardianStage {
        skinned,
        glb_bytes,
        elapsed_ms,
    })
}

fn build_rune_monolith(out_dir: &Path) -> Result<MonolithStage> {
    let start = Instant::now();

    let monolith = Model::sketch_extrude(
        ProfileShape::RoundedRectangle {
            center: [0.0, 0.0],
            size: [1.6, 1.2],
            radius: 0.16,
            segments: 4,
        },
        vec![],
        3.2,
    )?
    .chamfer_outer_caps(0.10)?
    .taper_z(0.75)?
    .auto_smooth(35.0)?
    .smart_uv_unwrap(SmartUvOptions {
        angle_limit_deg: 45.0,
        margin: 0.02,
        ..SmartUvOptions::default()
    })?
    .synthesize_material(
        "rune_monolith_stone",
        MaterialSynthOptions {
            preset: MaterialPreset::WeatheredStone,
            resolution: 256,
            wear_amount: 0.50,
            grime_amount: 0.40,
            top_coat: Some(TopCoatKind::Snow),
            top_coat_amount: 0.72,
            top_coat_threshold: 0.35,
            decals: vec![
                DecalSpec {
                    kind: DecalKind::CarvedRune,
                    position: [0.0, 0.525, 1.6],
                    normal: [0.0, 1.0, 0.0],
                    radius: 0.45,
                    rotation_deg: 0.0,
                    depth: 0.75,
                    opacity: 1.0,
                    color: Some([0.22, 0.85, 0.96]),
                    ..DecalSpec::default()
                },
                DecalSpec {
                    kind: DecalKind::CrackImpact,
                    position: [0.70, 0.0, 1.35],
                    normal: [1.0, 0.0, 0.0],
                    radius: 0.42,
                    rotation_deg: 18.0,
                    depth: 0.70,
                    opacity: 0.95,
                    ..DecalSpec::default()
                },
            ],
            ..MaterialSynthOptions::default()
        },
    )?
    .generate_lods(&[0.5, 0.25], LodMethod::Qem)?
    .fit_collision(AutoCollisionMode::ConvexHull, 1, 32, "rune_monolith")?;

    let asset = monolith.to_engine_asset("rune_monolith")?;
    assert_eq!(asset.embedded_textures.len(), 4);
    assert_eq!(asset.lods.len(), 2);
    assert_eq!(asset.colliders.len(), 1);

    let glb_bytes = asset.to_glb_bytes()?;
    let check = mesh_model::export_checks::check_glb_bytes(&glb_bytes)
        .map_err(MoldError::InvalidArgument)?;
    assert_eq!(check["ok"], json!(true), "rune_monolith GLB check: {check}");

    fs::write(out_dir.join("rune_monolith.glb"), &glb_bytes)?;
    let elapsed_ms = start.elapsed().as_secs_f64() * 1_000.0;

    Ok(MonolithStage {
        asset,
        glb_bytes,
        elapsed_ms,
    })
}

fn build_relic_pedestal_atlas(out_dir: &Path) -> Result<PedestalStage> {
    let start = Instant::now();

    let center_bore = Model::cylinder(0.35, 1.2, 16)?;
    let mut base = Model::box_solid([2.6, 2.6, 0.5])?.boolean_diff(&center_bore)?;
    base.remesh(IsotropicRemeshOptions {
        target_edge_length: Some(0.45),
        iterations: 3,
        feature_angle_deg: 35.0,
        ..IsotropicRemeshOptions::default()
    })?;

    let collar = Model::cylinder(0.95, 0.35, 20)?;
    let cap = Model::box_solid([1.4, 1.4, 0.25])?.chamfer_outer_caps(0.05)?;

    let mut assembly = Assembly::new();
    assembly
        .add_part("base", &base)?
        .add_part("collar", &collar)?
        .add_part("cap", &cap)?
        .place("base_0", "base", [0.0, 0.0, 0.0], [0.0, 0.0, 0.0])?
        .place_above("collar_0", "collar", "base_0", 0.02)?
        .place_above("cap_0", "cap", "collar_0", 0.02)?;

    let clearance = assembly.check_clearances(0.01)?;
    assert!(
        clearance.all_clear,
        "relic pedestal assembly clearance failed: {clearance:?}"
    );

    let part_presets = BTreeMap::from([
        (
            "base".to_owned(),
            MaterialSynthOptions {
                preset: MaterialPreset::Concrete,
                ..MaterialSynthOptions::default()
            },
        ),
        (
            "collar".to_owned(),
            MaterialSynthOptions {
                preset: MaterialPreset::BrushedMetal,
                ..MaterialSynthOptions::default()
            },
        ),
        (
            "cap".to_owned(),
            MaterialSynthOptions {
                preset: MaterialPreset::PaintedMetal,
                ..MaterialSynthOptions::default()
            },
        ),
    ]);

    let atlas_opts = AssemblyAtlasOptions {
        resolution: 256,
        material_name: "relic_pedestal_atlas".into(),
        part_presets,
        ..AssemblyAtlasOptions::default()
    };

    let atlas_path = out_dir.join("relic_pedestal_atlas.glb");
    let report = assembly.write_atlas_glb(&atlas_path, &atlas_opts)?;

    let check = mesh_model::export_checks::check_glb_bytes(&report.glb_bytes)
        .map_err(MoldError::InvalidArgument)?;
    assert_eq!(check["ok"], json!(true), "atlas GLB check: {check}");
    let doc = parse_glb_json(&report.glb_bytes)?;
    assert_eq!(doc["meshes"].as_array().map(Vec::len), Some(1));
    assert_eq!(
        doc["meshes"][0]["primitives"].as_array().map(Vec::len),
        Some(1)
    );
    assert_eq!(doc["materials"].as_array().map(Vec::len), Some(1));
    assert_eq!(doc["images"].as_array().map(Vec::len), Some(4));
    assert_eq!(report.uv_overlaps, 0);

    let elapsed_ms = start.elapsed().as_secs_f64() * 1_000.0;

    Ok(PedestalStage {
        report,
        clearance_pairs: clearance.pairs.len(),
        all_clear: clearance.all_clear,
        elapsed_ms,
    })
}

fn format_kib(bytes: usize) -> String {
    format!("{:.1} KiB", bytes as f64 / 1024.0)
}

fn main() -> Result<()> {
    let out_dir = env::args()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| env::temp_dir().join("mold_primitive_pack"));
    fs::create_dir_all(&out_dir)?;

    let total_start = Instant::now();

    let guardian = build_guardian(&out_dir)?;
    let monolith = build_rune_monolith(&out_dir)?;
    let pedestal = build_relic_pedestal_atlas(&out_dir)?;

    let total_ms = total_start.elapsed().as_secs_f64() * 1_000.0;

    let guardian_verts = guardian.skinned.asset.lod0.positions.len();
    let guardian_tris = guardian.skinned.asset.lod0.triangle_count;
    let guardian_draw_calls = guardian.skinned.asset.lod0.submeshes.len();

    let monolith_verts = monolith.asset.lod0.positions.len();
    let monolith_tris = monolith.asset.lod0.triangle_count;
    let monolith_draw_calls = monolith.asset.lod0.submeshes.len();

    let pedestal_verts = pedestal.report.merged_mesh.vertices.len();
    let pedestal_tris = pedestal.report.total_triangles;
    let pedestal_draw_calls = 1usize;

    let total_glb_bytes =
        guardian.glb_bytes.len() + monolith.glb_bytes.len() + pedestal.report.glb_bytes.len();

    let manifest = json!({
        "pack": "primitive_pack",
        "generator": "mold",
        "total_time_ms": (total_ms * 100.0).round() / 100.0,
        "total_glb_bytes": total_glb_bytes,
        "assets": [
            {
                "name": "guardian",
                "file": "guardian.glb",
                "kind": "skinned_character",
                "vertices": guardian_verts,
                "triangles": guardian_tris,
                "draw_calls": guardian_draw_calls,
                "lods": 1 + guardian.skinned.asset.lods.len(),
                "colliders": guardian.skinned.asset.colliders.len(),
                "bones": guardian.skinned.bones.len(),
                "morph_targets": guardian.skinned.morph_targets.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(),
                "clips": guardian.skinned.clips.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(),
                "embedded_textures": guardian.skinned.asset.embedded_textures.len(),
                "glb_bytes": guardian.glb_bytes.len(),
                "build_ms": (guardian.elapsed_ms * 100.0).round() / 100.0,
            },
            {
                "name": "rune_monolith",
                "file": "rune_monolith.glb",
                "kind": "static_prop_pbr_lod_collider",
                "vertices": monolith_verts,
                "triangles": monolith_tris,
                "draw_calls": monolith_draw_calls,
                "lods": 1 + monolith.asset.lods.len(),
                "lod_triangles": std::iter::once(monolith_tris)
                    .chain(monolith.asset.lods.iter().map(|l| l.triangle_count))
                    .collect::<Vec<_>>(),
                "colliders": monolith.asset.colliders.len(),
                "bones": 0,
                "morph_targets": [],
                "clips": [],
                "embedded_textures": monolith.asset.embedded_textures.len(),
                "glb_bytes": monolith.glb_bytes.len(),
                "build_ms": (monolith.elapsed_ms * 100.0).round() / 100.0,
            },
            {
                "name": "relic_pedestal_atlas",
                "file": "relic_pedestal_atlas.glb",
                "kind": "single_draw_call_assembly_atlas",
                "parts": pedestal.report.part_count,
                "instances": pedestal.report.instance_count,
                "vertices": pedestal_verts,
                "triangles": pedestal_tris,
                "draw_calls": pedestal_draw_calls,
                "lods": 1,
                "colliders": 0,
                "bones": 0,
                "morph_targets": [],
                "clips": [],
                "atlas_resolution": pedestal.report.resolution,
                "uv_coverage": (f64::from(pedestal.report.uv_coverage) * 1000.0).round() / 1000.0,
                "uv_overlaps": pedestal.report.uv_overlaps,
                "clearance_all_clear": pedestal.all_clear,
                "embedded_textures": pedestal.report.embedded_textures.len(),
                "glb_bytes": pedestal.report.glb_bytes.len(),
                "build_ms": (pedestal.elapsed_ms * 100.0).round() / 100.0,
            }
        ]
    });

    let manifest_path = out_dir.join("manifest.json");
    let manifest_text = serde_json::to_string_pretty(&manifest).map_err(|e| {
        MoldError::InvalidArgument(format!("failed to serialize manifest.json: {e}"))
    })?;
    fs::write(&manifest_path, &manifest_text)?;

    println!("Mold Zero-Parse Kiln / Primitive Asset Pack");
    println!(
        "=============================================================================================="
    );
    println!(
        "{:<22} {:>7} {:>7} {:>30} {:>12} {:>10}",
        "Asset", "Verts", "Tris", "Engine Payload", "GLB Size", "Time (ms)"
    );
    println!(
        "----------------------------------------------------------------------------------------------"
    );
    println!(
        "{:<22} {:>7} {:>7} {:>30} {:>12} {:>10.2}",
        "guardian.glb",
        guardian_verts,
        guardian_tris,
        format!(
            "{} bones, {} morph, {} clips",
            guardian.skinned.bones.len(),
            guardian.skinned.morph_targets.len(),
            guardian.skinned.clips.len()
        ),
        format_kib(guardian.glb_bytes.len()),
        guardian.elapsed_ms,
    );
    println!(
        "{:<22} {:>7} {:>7} {:>30} {:>12} {:>10.2}",
        "rune_monolith.glb",
        monolith_verts,
        monolith_tris,
        format!(
            "4 PNGs, {} LODs, {} UCX",
            1 + monolith.asset.lods.len(),
            monolith.asset.colliders.len()
        ),
        format_kib(monolith.glb_bytes.len()),
        monolith.elapsed_ms,
    );
    println!(
        "{:<22} {:>7} {:>7} {:>30} {:>12} {:>10.2}",
        "relic_pedestal_atlas",
        pedestal_verts,
        pedestal_tris,
        format!(
            "{} parts -> 1 draw call, 4 PNGs",
            pedestal.report.part_count
        ),
        format_kib(pedestal.report.glb_bytes.len()),
        pedestal.elapsed_ms,
    );
    println!(
        "----------------------------------------------------------------------------------------------"
    );
    println!(
        "{:<22} {:>7} {:>7} {:>30} {:>12} {:>10.2}",
        "TOTAL",
        guardian_verts + monolith_verts + pedestal_verts,
        guardian_tris + monolith_tris + pedestal_tris,
        "zero MCP / zero glTF parse",
        format_kib(total_glb_bytes),
        total_ms,
    );
    println!(
        "=============================================================================================="
    );

    println!("\nZero-Parse GPU Buffer Stats:");
    println!(
        "  [1] guardian (SkinnedEngineAsset): bones={}, joints={}, weights={}, morph_targets={} (deltas={}), clips={}",
        guardian.skinned.bones.len(),
        guardian.skinned.joints.len(),
        guardian.skinned.weights.len(),
        guardian.skinned.morph_targets.len(),
        guardian.skinned.morph_targets[0].position_deltas.len(),
        guardian.skinned.clips.len(),
    );
    println!(
        "  [2] rune_monolith (EngineAsset): LOD0={} tris, LOD1={} tris, LOD2={} tris, colliders={} (containment={:.1}%), textures={}",
        monolith_tris,
        monolith.asset.lods[0].triangle_count,
        monolith.asset.lods[1].triangle_count,
        monolith.asset.colliders.len(),
        monolith.asset.collider_containment.unwrap_or(0.0) * 100.0,
        monolith.asset.embedded_textures.len(),
    );
    println!(
        "  [3] relic_pedestal_atlas (AssemblyAtlasReport): parts={}, instances={}, clearance_pairs={} (all_clear={}), res={}px, uv_coverage={:.1}%, uv_overlaps={}, draw_calls=1",
        pedestal.report.part_count,
        pedestal.report.instance_count,
        pedestal.clearance_pairs,
        pedestal.all_clear,
        pedestal.report.resolution,
        pedestal.report.uv_coverage * 100.0,
        pedestal.report.uv_overlaps,
    );

    println!("\nExported Pack Directory: {}", out_dir.display());
    println!(
        "  guardian.glb             ({} bytes)",
        guardian.glb_bytes.len()
    );
    println!(
        "  rune_monolith.glb        ({} bytes)",
        monolith.glb_bytes.len()
    );
    println!(
        "  relic_pedestal_atlas.glb ({} bytes)",
        pedestal.report.glb_bytes.len()
    );
    println!("  manifest.json            ({} bytes)", manifest_text.len());

    Ok(())
}
