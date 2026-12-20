#![forbid(unsafe_code)]
//! End-to-end **Primitive** Vertical Slice Pack Compiler & **Kiln** Zero-Alloc Runtime Harness
//! (Phase 32).
//!
//! Compiles a complete playable vertical-slice `.moldpack` containing:
//! 1. `2×2` seam-matched river-carved `COLOR_0` streaming terrain (`build_tiled_terrain`).
//! 2. 7-piece 1-draw-call modular ruin kit (`build_modular_kit`).
//! 3. 22-bone `HeroBiped` `Heroic` hero painted with `CharacterPaintPreset::FrontierRanger`
//!    (4-PNG single-draw-call PBR), 3 facial morphs (`Smile`, `Snarl`, `Shock`), 2 looping clips
//!    (`IdleBreathe`, `WalkCycle`), 22 ragdoll capsules, and 6 anatomical sockets.
//! 4. Fitted zero-poke-through garment tunic (`extract_garment_shell` + `transfer_skin_weights_from`).
//! 5. Surface-snapped `AlphaCards` hair (`HairStyle::SweptBack`).
//! 6. Rigidly head-attached helmet (`attach_rigid_to_bone("head")`).
//! 7. `TimberWolf`-painted organic quadruped companion (`CharacterArchetype::Quadruped` +
//!    `CharacterPaintPreset::TimberWolf`).
//!
//! Packs everything into one single indexed `.moldpack` (`flags == 3` — `MOLDPAK_FLAG_INDEXED |
//! MOLDPAK_FLAG_EXTENDED_SKIN`) via [`MoldPackBuilder::to_bytes_indexed`], then benchmarks:
//! - `MoldPack::inspect_index` latency (`µs`)
//! - Lazy single-asset streaming (`MoldPack::load_asset_by_name`) for a terrain tile, ruin piece,
//!   and the hero (`µs`)
//! - Zero-allocation [`CharacterAnimator`] constructed via [`animator_from_moldpack_asset`]
//!   stepping 1,000 frames of `play_clip("idle_breathe")` -> `crossfade_to("walk_cycle", 0.35)`
//!   -> `apply_two_bone_ik("leg_l", "shin_l", "foot_l", ...)` -> `socket_world_matrix("hand_r_grip")`
//!   -> `ragdoll_world_capsules()` (`µs/frame`).
//!
//! Run with:
//! `cargo run --locked --release -p mold --example primitive_slice_pack -- [optional/output_dir]`

use mold::prelude::*;
use std::{env, fs, path::PathBuf, time::Instant};

fn bone_rest_world_pos(bones: &[EngineBone], index: usize) -> [f32; 3] {
    let mut pos = [0.0_f64; 3];
    let mut cur = Some(index);
    while let Some(i) = cur {
        let b = &bones[i];
        pos[0] += f64::from(b.rest_translation[0]);
        pos[1] += f64::from(b.rest_translation[1]);
        pos[2] += f64::from(b.rest_translation[2]);
        cur = b.parent.map(|p| p as usize);
    }
    [pos[0] as f32, pos[1] as f32, pos[2] as f32]
}

fn mat4_translation(m: &[f32; 16]) -> [f32; 3] {
    [m[12], m[13], m[14]]
}

fn dist3(a: [f32; 3], b: [f32; 3]) -> f32 {
    let dx = f64::from(a[0] - b[0]);
    let dy = f64::from(a[1] - b[1]);
    let dz = f64::from(a[2] - b[2]);
    (dx * dx + dy * dy + dz * dz).sqrt() as f32
}

fn main() -> Result<()> {
    let total_start = Instant::now();
    let out_dir = env::args()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| env::temp_dir().join("primitive_slice_pack"));
    fs::create_dir_all(&out_dir)?;

    // 1. 2x2 seam-matched river-carved streaming terrain.
    let terrain_start = Instant::now();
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
        scene_name: "primitive_slice_terrain".to_owned(),
    })?;
    let terrain_ms = terrain_start.elapsed().as_secs_f64() * 1_000.0;
    assert_eq!(terrain.tiles.len(), 4);
    assert!(terrain.max_seam_pos_error < 1e-5);
    assert!(terrain.max_seam_color_error < 1e-5);

    // 2. 7-piece 1-draw-call modular ruin kit.
    let kit_start = Instant::now();
    let kit = build_modular_kit(&ModularKitOptions {
        grid_size: 2.0,
        wall_height: 3.0,
        wall_thickness: 0.35,
        pieces: ModularPieceKind::all(),
        material_preset: MaterialPreset::WeatheredStone,
        top_coat: Some(TopCoatKind::Moss),
        top_coat_amount: 0.35,
        texture_resolution: 128,
        material_name: "ruin_kit_trim".to_owned(),
        scene_name: "primitive_slice_ruins".to_owned(),
    })?;
    let kit_ms = kit_start.elapsed().as_secs_f64() * 1_000.0;
    assert_eq!(kit.pieces.len(), 7);
    assert_eq!(kit.embedded_textures.len(), 4);

    // 3. 22-bone HeroBiped Heroic hero painted with FrontierRanger + 3 facial morphs + 2 clips +
    //    22 ragdoll capsules + 6 anatomical sockets.
    let hero_start = Instant::now();
    let (mut hero, hero_base) = Model::character_base(CharacterBaseOptions {
        archetype: CharacterArchetype::Heroic,
        pose: CharacterPose::APose,
        resolution: 24,
        ..CharacterBaseOptions::default()
    })?;
    let hero_paint = hero.synthesize_character_pbr(&CharacterPaintSpec {
        preset: CharacterPaintPreset::FrontierRanger,
        material_name: "frontier_ranger".to_owned(),
        resolution: 128,
        seed: 32,
        ..CharacterPaintSpec::default()
    })?;
    assert_eq!(hero_paint.embedded_textures.len(), 4);
    assert!(hero_paint.facial_features_painted);
    assert!(hero_paint.zones_painted >= 3);

    let mut hero = hero.auto_rig_preset(RigPreset::HeroBiped, None, AutoSkinOptions::default())?;
    hero.add_procedural_clip(AnimationPreset::IdleBreathe, 2.0, 0.80, None)?
        .add_procedural_clip(AnimationPreset::WalkCycle, 1.2, 0.65, None)?
        .add_procedural_morph_target(MorphPreset::Smile, "smile", 0.75)?
        .add_procedural_morph_target(MorphPreset::Snarl, "snarl", 0.65)?
        .add_procedural_morph_target(MorphPreset::Shock, "shock", 0.65)?;

    let hero_ragdoll = hero.fit_ragdoll(RagdollOptions::default())?;
    assert_eq!(hero_ragdoll.capsules.len(), 22);

    let hero_skinned = hero.to_skinned_engine_asset("frontier_ranger_hero")?;
    assert_eq!(hero_skinned.bones.len(), 22);
    assert_eq!(hero_skinned.morph_targets.len(), 3);
    assert_eq!(hero_skinned.clips.len(), 2);
    assert_eq!(hero_skinned.asset.embedded_textures.len(), 4);

    let hero_sockets: Vec<PackSocket> = hero_base
        .sockets
        .iter()
        .map(|s| {
            let bone_index = hero_skinned
                .bones
                .iter()
                .position(|b| b.name == s.bone_name)
                .unwrap_or(0);
            let bone_world = bone_rest_world_pos(&hero_skinned.bones, bone_index);
            PackSocket {
                name: s.name.clone(),
                bone_index: bone_index as u32,
                bone_name: hero_skinned.bones[bone_index].name.clone(),
                local_translation: [
                    s.position[0] as f32 - bone_world[0],
                    s.position[1] as f32 - bone_world[1],
                    s.position[2] as f32 - bone_world[2],
                ],
                local_rotation_quat: s.rotation_quat,
            }
        })
        .collect();
    assert_eq!(hero_sockets.len(), 6);
    assert!(hero_sockets.iter().any(|s| s.name == "hand_r_grip"));
    assert!(hero_sockets.iter().any(|s| s.name == "head_crown"));
    let hero_ms = hero_start.elapsed().as_secs_f64() * 1_000.0;

    // 4. Fitted zero-poke-through garment tunic (extract_garment_shell + transfer_skin_weights).
    let gear_start = Instant::now();
    let mut tunic_faces = Vec::new();
    tunic_faces.extend_from_slice(&hero_base.role_faces["torso"]);
    tunic_faces.extend_from_slice(&hero_base.role_faces["pelvis"]);
    let mut tunic = hero.extract_garment_shell(
        &tunic_faces,
        GarmentShellOptions {
            ease: 0.016,
            thickness: 0.008,
            hem_flare: 0.012,
            smooth_iterations: 1,
        },
    )?;
    let xfer = tunic.transfer_skin_weights_from(&hero, WeightTransferOptions::default())?;
    assert_eq!(xfer.transferred_vertices, tunic.mesh().vertices.len());
    let tunic_audit = tunic.audit_character(
        Some(&hero),
        CharacterAuditOptions {
            ground_tolerance: 2.0,
            ..CharacterAuditOptions::default()
        },
    )?;
    assert!(tunic_audit.watertight);
    assert_eq!(tunic_audit.garment_poke_through_vertices, Some(0));
    let tunic_skinned = tunic.to_skinned_engine_asset("ranger_tunic")?;
    assert_eq!(tunic_skinned.bones.len(), 22);

    // 5. Surface-snapped AlphaCards hair (SweptBack).
    let (hero_lo, hero_hi) = hero.bounds().expect("hero bounds");
    let head_z = hero_lo[2] + 0.915 * (hero_hi[2] - hero_lo[2]);
    let hair = Model::character_hair(
        HairOptions {
            style: HairStyle::SweptBack,
            geometry_mode: HairGeometryMode::AlphaCards,
            head_center: [0.0, 0.0, head_z],
            head_radius: 0.115,
            strand_count: 16,
            texture_resolution: 64,
            seed: 32,
            ..HairOptions::default()
        },
        Some(&hero),
    )?;
    assert_eq!(hair.embedded_textures().len(), 1);
    let hair_asset = hair.to_engine_asset("ranger_hair_swept_back")?;

    // 6. Rigidly head-attached helmet (attach_rigid_to_bone("head")).
    let hero_bones = hero
        .skin_definition()
        .expect("hero skin definition")
        .bones
        .clone();
    let mut helmet = Model::box_solid([0.28, 0.28, 0.22])?
        .chamfer_outer_caps(0.03)?
        .translate([0.0, 0.0, head_z + 0.05])?;
    helmet.attach_rigid_to_bone(&hero_bones, "head")?;
    let helmet_skinned = helmet.to_skinned_engine_asset("ranger_helmet")?;
    assert_eq!(helmet_skinned.bones.len(), 22);
    let gear_ms = gear_start.elapsed().as_secs_f64() * 1_000.0;

    // 7. TimberWolf-painted organic quadruped companion.
    let wolf_start = Instant::now();
    let (mut wolf, _wolf_base) = Model::character_base(CharacterBaseOptions {
        resolution: 22,
        ..CharacterBaseOptions::for_archetype(CharacterArchetype::Quadruped)
    })?;
    let wolf_paint = wolf.synthesize_character_pbr(&CharacterPaintSpec {
        preset: CharacterPaintPreset::TimberWolf,
        material_name: "timber_wolf".to_owned(),
        resolution: 128,
        seed: 77,
        ..CharacterPaintSpec::default()
    })?;
    assert_eq!(wolf_paint.embedded_textures.len(), 4);
    assert!(wolf_paint.coverage_ratio > 0.1);
    let wolf_asset = wolf.to_engine_asset("timber_wolf_companion")?;
    let wolf_ms = wolf_start.elapsed().as_secs_f64() * 1_000.0;

    // 8. Pack EVERYTHING into ONE single indexed `.moldpack` (`flags == 3`).
    let pack_start = Instant::now();
    let mut builder = MoldPackBuilder::new();
    builder
        .add_pack(&terrain.pack)
        .add_pack(&kit.pack)
        .add_skinned_asset_extended(&hero_skinned, Some(&hero_ragdoll), &hero_sockets)
        .add_skinned_asset(&tunic_skinned)
        .add_asset(&hair_asset)
        .add_skinned_asset(&helmet_skinned)
        .add_asset(&wolf_asset);

    let pack_bytes = builder.to_bytes_indexed()?;
    let pack_path = out_dir.join("primitive_vertical_slice.moldpack");
    fs::write(&pack_path, &pack_bytes)?;
    let pack_ms = pack_start.elapsed().as_secs_f64() * 1_000.0;

    // Verify `inspect_index` latency (µs) and flags == 3.
    let idx_start = Instant::now();
    let idx = MoldPack::inspect_index(&pack_bytes)?;
    let idx_us = idx_start.elapsed().as_secs_f64() * 1_000_000.0;
    assert_eq!(idx.header.version, MOLDPAK_VERSION);
    assert_eq!(
        idx.header.flags,
        MOLDPAK_FLAG_INDEXED | MOLDPAK_FLAG_EXTENDED_SKIN
    );
    assert_eq!(idx.header.flags, 3);
    assert_eq!(idx.assets.len(), 16); // 4 terrain tiles + 7 ruin pieces + 5 character/companion assets
    assert_eq!(idx.scenes.len(), 2);

    // Verify lazy single-asset streaming (µs) for terrain tile, ruin piece, and hero.
    let tile_stream_start = Instant::now();
    let streamed_tile = MoldPack::load_asset_by_name(&pack_bytes, "tile_1_1")?;
    let tile_stream_us = tile_stream_start.elapsed().as_secs_f64() * 1_000_000.0;
    assert_eq!(streamed_tile.name, "tile_1_1");
    assert_eq!(streamed_tile.textures.len(), 4);

    let ruin_stream_start = Instant::now();
    let streamed_ruin = MoldPack::load_asset_by_name(&pack_bytes, "kit_archway")?;
    let ruin_stream_us = ruin_stream_start.elapsed().as_secs_f64() * 1_000_000.0;
    assert_eq!(streamed_ruin.name, "kit_archway");
    assert_eq!(streamed_ruin.textures.len(), 4);

    let hero_stream_start = Instant::now();
    let streamed_hero = MoldPack::load_asset_by_name(&pack_bytes, "frontier_ranger_hero")?;
    let hero_stream_us = hero_stream_start.elapsed().as_secs_f64() * 1_000_000.0;
    assert_eq!(streamed_hero.name, "frontier_ranger_hero");
    assert_eq!(streamed_hero.textures.len(), 4);
    assert_eq!(
        streamed_hero
            .skin
            .as_ref()
            .expect("hero skin")
            .ragdoll_capsules
            .len(),
        22
    );

    // 9. Kiln zero-allocation CharacterAnimator 1,000-frame runtime harness.
    let mut anim = animator_from_moldpack_asset(&pack_bytes, "frontier_ranger_hero")?;
    assert_eq!(anim.skin_matrices().len(), 22);
    assert_eq!(anim.morph_weights().len(), 3);
    assert_eq!(anim.ragdoll_world_capsules().len(), 22);

    let leg_rest = mat4_translation(&anim.bone_world_matrix("leg_l").unwrap());
    let shin_rest = mat4_translation(&anim.bone_world_matrix("shin_l").unwrap());
    let foot_rest = mat4_translation(&anim.bone_world_matrix("foot_l").unwrap());
    let upper_len = dist3(leg_rest, shin_rest);
    let lower_len = dist3(shin_rest, foot_rest);
    let max_reach = (upper_len + lower_len) * 0.96;

    anim.play_clip("idle_breathe", true)?;
    anim.set_morph_weight("smile", 0.35)?;

    let frames: usize = 1_000;
    let dt = 1.0_f32 / 60.0_f32;
    let mut max_ik_err = 0.0_f32;
    let mut socket_checksum = 0.0_f64;
    let mut capsule_checksum = 0.0_f64;

    let runtime_start = Instant::now();
    for frame in 0..frames {
        if frame == 250 {
            anim.crossfade_to("walk_cycle", 0.35, true)?;
        }
        anim.tick(dt);

        // Compute a smooth terrain-contact foot target guaranteed inside the leg reach envelope.
        let leg_pos = mat4_translation(&anim.bone_world_matrix("leg_l").unwrap());
        let phase = (frame as f32) * 0.08;
        let desired_offset = [0.0_f32, 0.12 * phase.sin(), -0.82 * max_reach];
        let offset_len = dist3([0.0; 3], desired_offset);
        let scale = if offset_len > max_reach {
            max_reach / offset_len
        } else {
            1.0
        };
        let target = [
            leg_pos[0] + desired_offset[0] * scale,
            leg_pos[1] + desired_offset[1] * scale,
            leg_pos[2] + desired_offset[2] * scale,
        ];
        let ik = anim.apply_two_bone_ik("leg_l", "shin_l", "foot_l", target, [0.0, 1.0, 0.0])?;
        max_ik_err = max_ik_err.max(ik.reach_error);

        let grip = anim
            .socket_world_matrix("hand_r_grip")
            .expect("hand_r_grip socket");
        socket_checksum += f64::from(grip[12]) + f64::from(grip[13]) + f64::from(grip[14]);

        let caps = anim.ragdoll_world_capsules();
        capsule_checksum += f64::from(caps[0].start[2]) + f64::from(caps[21].end[2]);
    }
    let runtime_total_us = runtime_start.elapsed().as_secs_f64() * 1_000_000.0;
    let us_per_frame = runtime_total_us / (frames as f64);

    assert!(
        max_ik_err < 1e-3,
        "expected IK reach_error < 1e-3 across 1,000 frames, got {max_ik_err}"
    );
    assert!(socket_checksum.is_finite());
    assert!(capsule_checksum.is_finite());
    assert!(!anim.is_crossfading());
    assert_eq!(anim.active_clip(), Some("walk_cycle"));

    let total_ms = total_start.elapsed().as_secs_f64() * 1_000.0;

    println!("Primitive Vertical Slice Pack & Kiln Runtime Harness (Phase 32)");
    println!("================================================================================");
    println!(
        "Pack File       : {} ({:.1} KiB | flags={} | {} assets | {} scenes)",
        pack_path.display(),
        pack_bytes.len() as f64 / 1024.0,
        idx.header.flags,
        idx.assets.len(),
        idx.scenes.len()
    );
    println!("--------------------------------------------------------------------------------");
    println!("{:<28} {:>12} {:>36}", "Stage", "Time", "Key Metrics");
    println!(
        "{:<28} {:>10.2}ms {:>36}",
        "1. 2x2 Tiled Terrain",
        terrain_ms,
        format!(
            "4 tiles seam={:.1e}/{:.1e}",
            terrain.max_seam_pos_error, terrain.max_seam_color_error
        )
    );
    println!(
        "{:<28} {:>10.2}ms {:>36}",
        "2. 7pc Modular Ruin Kit", kit_ms, "7 pieces 1dc 4 PNGs"
    );
    println!(
        "{:<28} {:>10.2}ms {:>36}",
        "3. 22b Hero + FrontierPBR",
        hero_ms,
        format!("22b 3m 2c 22cap 6sock ({}z 4png)", hero_paint.zones_painted)
    );
    println!(
        "{:<28} {:>10.2}ms {:>36}",
        "4-6. Tunic+Hair+Helmet",
        gear_ms,
        format!("poke=0 hair={}tri helmet=head", hair.triangle_count()?)
    );
    println!(
        "{:<28} {:>10.2}ms {:>36}",
        "7. TimberWolf Companion",
        wolf_ms,
        format!(
            "{}v cov={:.2} 4png",
            wolf.mesh().vertices.len(),
            wolf_paint.coverage_ratio
        )
    );
    println!(
        "{:<28} {:>10.2}ms {:>36}",
        "8. Indexed MOLDPAK1 Write",
        pack_ms,
        format!("flags=3 ({:.1} KiB)", pack_bytes.len() as f64 / 1024.0)
    );
    println!("--------------------------------------------------------------------------------");
    println!(
        "Index & Lazy Stream : inspect_index={:.1} us | tile_1_1={:.1} us | kit_archway={:.1} us | hero={:.1} us",
        idx_us, tile_stream_us, ruin_stream_us, hero_stream_us
    );
    println!(
        "Kiln Runtime (1000f): {:.2} us/frame ({:.2} ms total) | max_ik_err={:.2e} | 22 mats + 22 caps + 6 sockets",
        us_per_frame,
        runtime_total_us / 1_000.0,
        max_ik_err
    );
    println!("Total End-to-End    : {:.2} ms", total_ms);
    println!("================================================================================");

    Ok(())
}
