#![forbid(unsafe_code)]
//! Pure-Rust **Kiln / Primitive** character authoring demo (Phase 30).
//!
//! Demonstrates Mold's end-to-end character pipeline in pure Rust (`crates/mold`):
//! 1. Half-body modeling on `+X` -> watertight symmetry `Model::mirror_weld(MirrorAxis::X)`
//!    -> subdivision & `Z = 0` grounding.
//! 2. `RigPreset::Biped` auto-rigging, `IdleBreathe` + `WalkCycle` procedural clips, facial morph
//!    targets (`MorphPreset::Smile` + `MorphPreset::BlinkL`), `Model::mirror_morph_target`
//!    (`blink_l` -> `blink_r`), and `Model::mirror_skin_weights`.
//! 3. Fitted tunic garment shell -> body-to-garment `Model::transfer_skin_weights_from`
//!    (`WeightTransferMode::SmoothNearestSurface`) with clip inheritance.
//! 4. Rigid helmet prop -> 100% bone binding via `Model::attach_rigid_to_bone(&bones, "head")`.
//! 5. Surface-snapped `HairStyle::SweptBack` (`HairGeometryMode::AlphaCards` with embedded RGBA
//!    PNG cutout) + `HairStyle::Beard` (`HairGeometryMode::StylizedClumps`) via
//!    `Model::character_hair`.
//! 6. Quantitative character readiness audit via `Model::audit_character` (grounding, symmetry,
//!    watertightness, clip stress, `animation_ready == true`).
//!
//! Run with:
//! `cargo run --locked --release -p mold --example kiln_character_demo -- [optional/output_dir]`

use mold::prelude::*;
use std::{env, fs, path::PathBuf, time::Instant};

fn main() -> Result<()> {
    let out_dir = env::args()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| env::temp_dir().join("kiln_character_demo"));
    fs::create_dir_all(&out_dir)?;

    // 1. Half-body on +X -> mirror_weld(X) -> subdivide -> ground cleanly on Z = 0.
    let body_start = Instant::now();
    let mut half_body = Model::box_solid([0.35, 0.30, 1.80])?.translate([0.175, 0.0, 0.90])?;
    let mirror_report = half_body.mirror_weld(MirrorWeldOptions {
        axis: MirrorAxis::X,
        keep_positive: true,
        clip_center: true,
        weld_tolerance: 1e-3,
        offset_mirrored_uv: false,
    })?;
    assert!(
        mirror_report.closed_manifold,
        "mirror_weld must produce a watertight closed manifold"
    );
    assert!(mirror_report.welded_center_vertices > 0);

    let mut hero = half_body.subdivide(2)?;
    let (lo, _) = hero.bounds().expect("hero body bounds");
    if lo[2].abs() > 1e-6 {
        hero = hero.translate([0.0, 0.0, -lo[2]])?;
    }
    let (hero_lo, hero_hi) = hero.bounds().expect("grounded hero bounds");
    let hero_height = hero_hi[2] - hero_lo[2];
    let body_ms = body_start.elapsed().as_secs_f64() * 1_000.0;

    // 2. Auto-rig (Biped), add IdleBreathe + WalkCycle, author Smile + BlinkL,
    //    mirror BlinkL -> BlinkR, and mirror L/R skin weights.
    let rig_start = Instant::now();
    let mut hero = hero.auto_rig_preset(RigPreset::Biped, None, AutoSkinOptions::default())?;
    hero.add_procedural_clip(AnimationPreset::IdleBreathe, 2.0, 0.80, None)?
        .add_procedural_clip(AnimationPreset::WalkCycle, 1.2, 0.65, None)?
        .add_procedural_morph_target(MorphPreset::Smile, "smile", 0.75)?
        .add_procedural_morph_target(MorphPreset::BlinkL, "blink_l", 0.80)?
        .mirror_morph_target("blink_l", "blink_r", 1e-3)?;
    let mirror_weights_report = hero.mirror_skin_weights(MirrorWeightsOptions::default())?;
    let rig_ms = rig_start.elapsed().as_secs_f64() * 1_000.0;

    let hero_skin = hero
        .skin_definition()
        .expect("hero must carry a validated skin definition");
    assert_eq!(hero_skin.bones.len(), 13);
    assert_eq!(hero_skin.clips.len(), 2);
    assert_eq!(hero_skin.morph_targets.len(), 3);
    assert!(mirror_weights_report.paired_bones >= 8);
    assert!(mirror_weights_report.mirrored_vertices > 0);

    let hero_glb_path = out_dir.join("kiln_hero_body.glb");
    hero.write_skinned_glb(&hero_glb_path)?;
    let hero_glb_bytes = fs::metadata(&hero_glb_path)?.len();

    // 3. Fitted tunic garment shell -> transfer body skin weights (SmoothNearestSurface).
    let garment_start = Instant::now();
    let mut tunic = Model::box_solid([0.82, 0.44, 0.86])?
        .subdivide(2)?
        .translate([0.0, 0.0, hero_lo[2] + 0.56 * hero_height])?;
    let transfer_report = tunic.transfer_skin_weights_from(
        &hero,
        WeightTransferOptions {
            mode: WeightTransferMode::SmoothNearestSurface,
            smooth_iterations: 2,
            smooth_factor: 0.35,
            max_influences: 4,
            copy_clips: true,
        },
    )?;
    let garment_ms = garment_start.elapsed().as_secs_f64() * 1_000.0;

    assert_eq!(
        transfer_report.transferred_vertices,
        tunic.mesh().vertices.len()
    );
    assert_eq!(
        transfer_report.mode,
        WeightTransferMode::SmoothNearestSurface
    );
    let tunic_skin = tunic
        .skin_definition()
        .expect("tunic must receive transferred skin definition");
    assert_eq!(tunic_skin.bones.len(), 13);
    assert_eq!(tunic_skin.clips.len(), 2);

    let tunic_glb_path = out_dir.join("kiln_hero_tunic.glb");
    tunic.write_skinned_glb(&tunic_glb_path)?;

    // 4. Rigid helmet prop -> 100% bound to "head" bone.
    let armor_start = Instant::now();
    let head_z = hero_lo[2] + 0.90 * hero_height;
    let bones = hero_skin.bones.clone();
    let mut helmet = Model::box_solid([0.34, 0.34, 0.28])?
        .subdivide(1)?
        .translate([0.0, 0.0, head_z])?;
    helmet.attach_rigid_to_bone(&bones, "head")?;
    let armor_ms = armor_start.elapsed().as_secs_f64() * 1_000.0;

    let helmet_skin = helmet
        .skin_definition()
        .expect("helmet must be rigidly bound to head");
    let head_idx = bones.iter().position(|b| b.name == "head").unwrap() as u32;
    assert!(
        helmet_skin
            .weights
            .iter()
            .all(|w| w.len() == 1 && w[0].bone == head_idx && (w[0].weight - 1.0).abs() < 1e-6)
    );
    let helmet_glb_path = out_dir.join("kiln_hero_helmet.glb");
    helmet.write_skinned_glb(&helmet_glb_path)?;

    // 5. Surface-snapped SweptBack AlphaCards hair + Beard StylizedClumps.
    let hair_start = Instant::now();
    let head_center = [0.0, 0.0, head_z];
    let head_radius = 0.14;
    let swept_hair = Model::character_hair(
        HairOptions {
            style: HairStyle::SweptBack,
            geometry_mode: HairGeometryMode::AlphaCards,
            head_center,
            head_radius,
            strand_count: 16,
            texture_resolution: 64,
            seed: 30,
            ..HairOptions::default()
        },
        Some(&hero),
    )?;
    let beard = Model::character_hair(
        HairOptions {
            style: HairStyle::Beard,
            geometry_mode: HairGeometryMode::StylizedClumps,
            head_center,
            head_radius,
            strand_count: 10,
            seed: 31,
            ..HairOptions::default()
        },
        Some(&hero),
    )?;
    let hair_ms = hair_start.elapsed().as_secs_f64() * 1_000.0;

    assert_eq!(swept_hair.embedded_textures().len(), 1);
    assert!(swept_hair.triangle_count()? > 0);
    assert!(beard.triangle_count()? > 0);
    let hair_glb_path = out_dir.join("kiln_hero_hair.glb");
    swept_hair.write_glb("kiln_hero_hair", &hair_glb_path)?;
    let beard_glb_path = out_dir.join("kiln_hero_beard.glb");
    beard.write_glb("kiln_hero_beard", &beard_glb_path)?;

    // 6. Quantitative character readiness audit.
    let audit_start = Instant::now();
    let audit = hero.audit_character(None, CharacterAuditOptions::default())?;
    let audit_ms = audit_start.elapsed().as_secs_f64() * 1_000.0;

    assert!(
        audit.is_grounded,
        "hero must be grounded on Z = 0: {audit:?}"
    );
    assert!(audit.watertight, "hero must be watertight: {audit:?}");
    assert!(
        audit.animation_ready,
        "hero must be animation_ready: {audit:?}"
    );
    assert!(
        audit.symmetry_max_error < 1e-4,
        "hero must maintain tight X=0 symmetry, got {}",
        audit.symmetry_max_error
    );
    assert_eq!(audit.bone_count, 13);
    assert_eq!(audit.morph_count, 3);
    assert_eq!(audit.clip_count, 2);

    println!("Kiln / Primitive Phase 30 Character Authoring Pipeline Summary");
    println!("================================================================================");
    println!("Output Dir      : {}", out_dir.display());
    println!("--------------------------------------------------------------------------------");
    println!("{:<24} {:>10} {:>42}", "Stage", "Time ms", "Key Metrics");
    println!(
        "{:<24} {:>10.2} {:>42}",
        "1. Mirror-Weld Body",
        body_ms,
        format!(
            "closed={} welded={} h={:.2}m",
            mirror_report.closed_manifold, mirror_report.welded_center_vertices, hero_height
        )
    );
    println!(
        "{:<24} {:>10.2} {:>42}",
        "2. Biped Rig + Morphs",
        rig_ms,
        format!(
            "13b 2clips 3morphs sym_bones={}",
            mirror_weights_report.paired_bones
        )
    );
    println!(
        "{:<24} {:>10.2} {:>42}",
        "3. Tunic Weight Xfer",
        garment_ms,
        format!(
            "{}v mean_d={:.3}m max_d={:.3}m",
            transfer_report.transferred_vertices,
            transfer_report.mean_surface_distance,
            transfer_report.max_surface_distance
        )
    );
    println!(
        "{:<24} {:>10.2} {:>42}",
        "4. Rigid Helmet Attach",
        armor_ms,
        format!("bone='head' ({}v @ w=1.0)", helmet.mesh().vertices.len())
    );
    println!(
        "{:<24} {:>10.2} {:>42}",
        "5. Hair Cards + Beard",
        hair_ms,
        format!(
            "cards={}tri/1png beard={}tri",
            swept_hair.triangle_count()?,
            beard.triangle_count()?
        )
    );
    println!(
        "{:<24} {:>10.2} {:>42}",
        "6. Character Audit",
        audit_ms,
        format!(
            "ready={} ground={} sym={:.1e}",
            audit.animation_ready, audit.is_grounded, audit.symmetry_max_error
        )
    );
    println!("--------------------------------------------------------------------------------");
    println!(
        "Artifacts       : {} ({:.1} KiB) | {} | {} | {} | {}",
        hero_glb_path.display(),
        hero_glb_bytes as f64 / 1024.0,
        tunic_glb_path.display(),
        helmet_glb_path.display(),
        hair_glb_path.display(),
        beard_glb_path.display()
    );
    println!("================================================================================");

    Ok(())
}
