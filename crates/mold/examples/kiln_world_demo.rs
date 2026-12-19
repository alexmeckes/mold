#![forbid(unsafe_code)]
//! Pure-Rust **Kiln / Primitive** streaming world, modular kit, ragdoll, clip blending & 2-bone IK demo.
//!
//! Demonstrates Phase 29 end-to-end in pure Rust (`crates/mold`):
//! 1. Seam-matched `2x2` river-carved `COLOR_0` streaming terrain (`build_tiled_terrain`),
//!    serialized to `primitive_tiled_terrain.moldpack` with timed `MoldPack::inspect_index` (µs)
//!    and lazy single-tile streaming `MoldPack::load_asset_by_name(&bytes, "tile_1_1")` (µs).
//! 2. Grid-snapping 7-piece 1-draw-call modular ruin kit (`build_modular_kit`), written to
//!    `primitive_modular_kit.moldpack` + `primitive_modular_kit.glb` with timed lazy single-piece
//!    load `MoldPack::load_asset_by_name(&bytes, "kit_archway")` (µs).
//! 3. Rigged 13-bone Guardian with `IdleBreathe` + `WalkCycle` SLERP-blended into `"walk_idle_50"`
//!    (`Model::blend_clips`), 13 auto-fitted per-bone ragdoll capsules (`Model::fit_ragdoll`), and
//!    analytic 2-bone foot-grounding IK (`solve_two_bone_ik`) onto an uneven terrain target.
//!
//! Run with:
//! `cargo run --locked --release -p mold --example kiln_world_demo -- [optional/output_dir]`

use mold::prelude::*;
use std::{env, fs, path::PathBuf, time::Instant};

fn main() -> Result<()> {
    let out_dir = env::args()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| env::temp_dir().join("kiln_world_demo"));
    fs::create_dir_all(&out_dir)?;

    // 1. 2x2 river-carved COLOR_0 tiled streaming terrain.
    let terrain_build_start = Instant::now();
    let terrain = build_tiled_terrain(&TiledTerrainOptions {
        tiles_x: 2,
        tiles_y: 2,
        tile_size: 8.0,
        subdivisions_per_tile: 8,
        height_scale: 1.6,
        seed: 42,
        origin: [0.0, 0.0, 0.0],
        carve_kind: Some(CarveKind::River),
        path_points: vec![[-7.5, -2.5], [0.0, 0.8], [7.5, 2.5]],
        path_width: 2.0,
        path_depth: 0.9,
        path_bank_slope: 0.75,
        vertex_color_mode: Some(VertexColorMode::TerrainSplat),
        material_preset: MaterialPreset::WeatheredStone,
        top_coat: Some(TopCoatKind::Moss),
        texture_resolution: 128,
        lod_ratios: vec![0.5],
        build_colliders: true,
        scene_name: "primitive_river_valley".to_owned(),
    })?;
    let terrain_pack_bytes = terrain.pack.to_bytes()?;
    let terrain_pack_path = out_dir.join("primitive_tiled_terrain.moldpack");
    fs::write(&terrain_pack_path, &terrain_pack_bytes)?;
    let terrain_build_ms = terrain_build_start.elapsed().as_secs_f64() * 1_000.0;

    assert_eq!(terrain.tiles.len(), 4);
    assert!(
        terrain.max_seam_pos_error < 1e-5,
        "expected zero seam position error, got {}",
        terrain.max_seam_pos_error
    );
    assert!(
        terrain.max_seam_color_error < 1e-5,
        "expected zero seam COLOR_0 error, got {}",
        terrain.max_seam_color_error
    );
    assert_eq!(&terrain_pack_bytes[0..8], MOLDPAK_MAGIC);

    let terrain_index_start = Instant::now();
    let terrain_index = MoldPack::inspect_index(&terrain_pack_bytes)?;
    let terrain_index_us = terrain_index_start.elapsed().as_secs_f64() * 1_000_000.0;
    assert_eq!(terrain_index.header.version, MOLDPAK_VERSION);
    assert_eq!(terrain_index.header.flags, MOLDPAK_FLAG_INDEXED);
    assert_eq!(terrain_index.assets.len(), 4);
    assert_eq!(terrain_index.scenes.len(), 1);

    let tile_load_start = Instant::now();
    let streamed_tile = MoldPack::load_asset_by_name(&terrain_pack_bytes, "tile_1_1")?;
    let tile_load_us = tile_load_start.elapsed().as_secs_f64() * 1_000_000.0;
    assert_eq!(streamed_tile.name, "tile_1_1");
    assert_eq!(streamed_tile.textures.len(), 4);
    assert_eq!(
        streamed_tile.lods[0].colors.len(),
        streamed_tile.lods[0].positions.len()
    );
    assert!(!streamed_tile.colliders.is_empty());

    // 2. 7-piece 1-draw-call modular ruin kit.
    let kit_build_start = Instant::now();
    let kit = build_modular_kit(&ModularKitOptions {
        grid_size: 2.0,
        wall_height: 3.0,
        wall_thickness: 0.35,
        pieces: ModularPieceKind::all(),
        material_preset: MaterialPreset::WeatheredStone,
        top_coat: Some(TopCoatKind::Moss),
        top_coat_amount: 0.35,
        texture_resolution: 128,
        material_name: "ruin_trim".to_owned(),
        scene_name: "ruin_courtyard".to_owned(),
    })?;
    let kit_pack_bytes = kit.pack.to_bytes()?;
    let kit_pack_path = out_dir.join("primitive_modular_kit.moldpack");
    let kit_glb_path = out_dir.join("primitive_modular_kit.glb");
    fs::write(&kit_pack_path, &kit_pack_bytes)?;
    fs::write(&kit_glb_path, &kit.single_draw_call_glb)?;
    let kit_build_ms = kit_build_start.elapsed().as_secs_f64() * 1_000.0;

    assert_eq!(kit.pieces.len(), 7);
    assert_eq!(kit.embedded_textures.len(), 4);

    let kit_index_start = Instant::now();
    let kit_index = MoldPack::inspect_index(&kit_pack_bytes)?;
    let kit_index_us = kit_index_start.elapsed().as_secs_f64() * 1_000_000.0;
    assert_eq!(kit_index.assets.len(), 7);
    assert_eq!(kit_index.scenes.len(), 1);

    let piece_load_start = Instant::now();
    let streamed_archway = MoldPack::load_asset_by_name(&kit_pack_bytes, "kit_archway")?;
    let piece_load_us = piece_load_start.elapsed().as_secs_f64() * 1_000_000.0;
    assert_eq!(streamed_archway.name, "kit_archway");
    assert_eq!(streamed_archway.materials.len(), 1);
    assert_eq!(streamed_archway.textures.len(), 4);

    // 3. Rigged Guardian: IdleBreathe + WalkCycle -> SLERP blend "walk_idle_50", 13 ragdoll capsules,
    //    and analytic 2-bone foot-grounding IK onto an uneven terrain slope.
    let char_start = Instant::now();
    let mut guardian = Model::box_solid([1.2, 0.8, 2.0])?
        .subdivide(2)?
        .auto_rig_preset(RigPreset::Biped, None, AutoSkinOptions::default())?;
    guardian
        .add_procedural_clip(AnimationPreset::IdleBreathe, 2.0, 0.85, None)?
        .add_procedural_clip(AnimationPreset::WalkCycle, 1.2, 0.70, None)?
        .blend_clips("idle_breathe", "walk_cycle", 0.5, "walk_idle_50", 9)?;

    let skin_def = guardian
        .skin_definition()
        .expect("guardian must carry a validated skin definition");
    assert_eq!(skin_def.bones.len(), 13);
    assert_eq!(skin_def.clips.len(), 3);
    let blended_clip = skin_def
        .clips
        .iter()
        .find(|c| c.name == "walk_idle_50")
        .expect("walk_idle_50 clip registered");
    assert_eq!(blended_clip.keys.len(), 9);

    let ragdoll = guardian.fit_ragdoll(RagdollOptions::default())?;
    assert_eq!(ragdoll.capsules.len(), 13);
    assert!(ragdoll.total_mass_kg > 0.0);

    // Ground the right leg (hip -> knee -> ankle) onto an uneven terrain contact point.
    let terrain_foot_z = terrain
        .tiles
        .first()
        .and_then(|t| t.mesh.vertices.values().next())
        .map_or(0.18, |p| (p[2] * 0.15).clamp(-0.12, 0.25) + 0.14);
    let ik_start = Instant::now();
    let foot_ik = solve_two_bone_ik(
        [0.18, 0.0, 0.92],
        [0.18, 0.03, 0.48],
        [0.18, 0.0, 0.05],
        [0.18, 0.08, terrain_foot_z],
        [0.0, 1.0, 0.0],
    )?;
    let ik_us = ik_start.elapsed().as_secs_f64() * 1_000_000.0;
    let char_ms = char_start.elapsed().as_secs_f64() * 1_000.0;

    assert!(
        foot_ik.reach_error < 1e-4,
        "expected exact analytic 2-bone IK reach, got error {}",
        foot_ik.reach_error
    );
    assert!(!foot_ik.clamped);

    println!("Kiln / Primitive Phase 29 Streaming World, Modular Kit & Character Physics Summary");
    println!("==================================================================================");
    println!("Output Dir     : {}", out_dir.display());
    println!("----------------------------------------------------------------------------------");
    println!(
        "{:<22} {:>10} {:>10} {:>12} {:>18}",
        "Subsystem", "Build ms", "Index us", "Stream us", "Key Metric"
    );
    println!(
        "{:<22} {:>10.2} {:>10.2} {:>12.2} {:>18}",
        "2x2 Tiled Terrain",
        terrain_build_ms,
        terrain_index_us,
        tile_load_us,
        format!(
            "pos={:.1e} col={:.1e}",
            terrain.max_seam_pos_error, terrain.max_seam_color_error
        )
    );
    println!(
        "{:<22} {:>10.2} {:>10.2} {:>12.2} {:>18}",
        "7pc Modular Ruin Kit",
        kit_build_ms,
        kit_index_us,
        piece_load_us,
        format!(
            "1dc {:.1} KiB GLB",
            kit.single_draw_call_glb.len() as f64 / 1024.0
        )
    );
    println!(
        "{:<22} {:>10.2} {:>10} {:>12.2} {:>18}",
        "Guardian Physics/IK",
        char_ms,
        "-",
        ik_us,
        format!(
            "{} cap {:.1}kg err={:.1e}",
            ragdoll.capsules.len(),
            ragdoll.total_mass_kg,
            foot_ik.reach_error
        )
    );
    println!("----------------------------------------------------------------------------------");
    println!(
        "Terrain Pack   : {} ({:.1} KiB | {} tiles | {} verts | {} tris | tile_1_1 LODs={} UCX={})",
        terrain_pack_path.display(),
        terrain_pack_bytes.len() as f64 / 1024.0,
        terrain.tiles.len(),
        terrain.total_vertices,
        terrain.total_triangles,
        streamed_tile.lods.len(),
        streamed_tile.colliders.len()
    );
    println!(
        "Modular Kit    : {} ({:.1} KiB | {} pieces | 1-draw-call GLB: {})",
        kit_pack_path.display(),
        kit_pack_bytes.len() as f64 / 1024.0,
        kit.pieces.len(),
        kit_glb_path.display()
    );
    println!(
        "Guardian Rig   : {} bones | {} clips (blended 'walk_idle_50'={} keys) | {} capsules ({:.2} kg) | IK end={:?}",
        skin_def.bones.len(),
        skin_def.clips.len(),
        blended_clip.keys.len(),
        ragdoll.capsules.len(),
        ragdoll.total_mass_kg,
        foot_ik.solved_end
    );
    println!("==================================================================================");

    Ok(())
}
