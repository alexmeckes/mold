#![forbid(unsafe_code)]
//! End-to-end **Primitive** Vertical Slice Pack Compiler & **Kiln** Zero-Alloc Runtime Harness
//! (Phase 34).
//!
//! Compiles a complete playable vertical-slice `.moldpack` containing:
//! 1. `2×2` seam-matched river-carved `COLOR_0` streaming terrain (`build_tiled_terrain`).
//! 2. 7-piece 1-draw-call modular ruin kit (`build_modular_kit`).
//! 3. 22-bone `HeroBiped` `Heroic` hero painted with `CharacterPaintPreset::FrontierRanger`
//!    (4-PNG single-draw-call PBR), 3 facial morphs (`Smile`, `Snarl`, `Shock`), 4 procedural
//!    clips (`IdleBreathe`, `WalkCycle`, `RunCycle`, `SwordSlash`), 22 ragdoll capsules, and
//!    6 anatomical sockets.
//! 4. Fitted zero-poke-through garment tunic (`extract_garment_shell` + `transfer_skin_weights_from`).
//! 5. Surface-snapped `AlphaCards` hair (`HairStyle::SweptBack`).
//! 6. Rigidly head-attached helmet (`attach_rigid_to_bone("head")`).
//! 7. Unified **2-draw-call** (`1` opaque PBR atlas + `1` alpha-cutout hair) dressed hero
//!    (`dressed_ranger_hero`) composed via [`compose_skinned_character`].
//! 8. `TimberWolf`-painted organic quadruped companion (`CharacterArchetype::Quadruped` +
//!    `CharacterPaintPreset::TimberWolf`).
//! 9. `1.40 m` `Stout` ally (`stout_scout`, 22-bone `HeroBiped`) with cross-proportion retargeted
//!    `run_cycle` and `sword_slash` clips via [`retarget_clip`].
//!
//! Packs everything into one single indexed `.moldpack` (`flags == 3` — `MOLDPAK_FLAG_INDEXED |
//! MOLDPAK_FLAG_EXTENDED_SKIN`) via [`MoldPackBuilder::to_bytes_indexed`], then benchmarks:
//! - `MoldPack::inspect_index` latency (`µs`)
//! - Lazy single-asset streaming (`MoldPack::load_asset_by_name`) for a terrain tile, ruin piece,
//!   composed hero, and retargeted `stout_scout` (`µs`)
//! - Kiln [`WorldStreamer`] (`from_moldpack_bytes` -> `update_camera([0.0, 0.0, 1.5], 20.0, 40.0)`
//!   -> 1,000 `sample_terrain_height(x, y)` queries in `µs/sample`)
//! - Zero-allocation [`CharacterAnimator`] stepping 1,000 frames of 3-sample `BlendSpace2D`
//!   (`idle_breathe` / `walk_cycle` / `run_cycle`) + masked upper-body `sword_slash` overlay +
//!   live 4-bone `apply_look_at` (`neck`/`head`/`eye_l`/`eye_r`) + secondary-motion
//!   [`SpringChainConfig`] + live terrain-sampled `sample_terrain_height` feeding
//!   `apply_two_bone_ik("leg_l", "shin_l", "foot_l", ...)` -> `socket_world_matrix("hand_r_grip")`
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

    // 3. 22-bone HeroBiped Heroic hero painted with FrontierRanger + 3 facial morphs + 4 clips
    //    (IdleBreathe, WalkCycle, RunCycle, SwordSlash) + 22 ragdoll capsules + 6 anatomical sockets.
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
        .add_procedural_clip(AnimationPreset::RunCycle, 0.75, 0.85, None)?
        .add_procedural_clip(AnimationPreset::SwordSlash, 0.85, 0.85, None)?
        .add_procedural_morph_target(MorphPreset::Smile, "smile", 0.75)?
        .add_procedural_morph_target(MorphPreset::Snarl, "snarl", 0.65)?
        .add_procedural_morph_target(MorphPreset::Shock, "shock", 0.65)?;

    let hero_ragdoll = hero.fit_ragdoll(RagdollOptions::default())?;
    assert_eq!(hero_ragdoll.capsules.len(), 22);

    let hero_skinned = hero.to_skinned_engine_asset("frontier_ranger_hero")?;
    assert_eq!(hero_skinned.bones.len(), 22);
    assert_eq!(hero_skinned.morph_targets.len(), 3);
    assert_eq!(hero_skinned.clips.len(), 4);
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
    assert_eq!(hero_sockets.len(), 7);
    assert!(hero_sockets.iter().any(|s| s.name == "hand_r_grip"));
    assert!(hero_sockets.iter().any(|s| s.name == "weapon_hand_r"));
    assert!(hero_sockets.iter().any(|s| s.name == "head_crown"));
    let hero_ms = hero_start.elapsed().as_secs_f64() * 1_000.0;

    // 4. Fitted zero-poke-through garment tunic (extract_garment_shell + transfer_skin_weights).
    let gear_start = Instant::now();
    let mut tunic_faces = Vec::new();
    tunic_faces.extend_from_slice(&hero_base.role_faces["torso"]);
    tunic_faces.extend_from_slice(&hero_base.role_faces["pelvis"]);
    let mut tunic = hero
        .extract_garment_shell(
            &tunic_faces,
            GarmentShellOptions {
                ease: 0.016,
                thickness: 0.008,
                hem_flare: 0.012,
                smooth_iterations: 1,
            },
        )?
        .assign_material_all(
            "ranger_tunic",
            PbrMaterial::new("ranger_tunic", [0.22, 0.34, 0.24, 1.0]).roughness(0.82),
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
        .translate([0.0, 0.0, head_z + 0.05])?
        .assign_material_all(
            "ranger_helmet",
            PbrMaterial::new("ranger_helmet", [0.56, 0.60, 0.65, 1.0])
                .metallic(0.85)
                .roughness(0.32),
        )?;
    helmet.attach_rigid_to_bone(&hero_bones, "head")?;
    let helmet_skinned = helmet.to_skinned_engine_asset("ranger_helmet")?;
    assert_eq!(helmet_skinned.bones.len(), 22);
    let gear_ms = gear_start.elapsed().as_secs_f64() * 1_000.0;

    // 6b. Compose 4-part dressed hero (body + tunic + helmet + hair) into ONE 2-draw-call
    //     (1 opaque PBR atlas + 1 alpha-cutout hair) unified skinned PackAsset.
    let compose_start = Instant::now();
    let body_part = CharacterPartInput {
        name: "body".to_owned(),
        mesh: hero.mesh().clone(),
        skin: Some(
            hero.skin_definition()
                .expect("hero skin definition")
                .clone(),
        ),
        rigid_bone_name: None,
        materials: hero.materials().clone(),
        embedded_textures: hero.embedded_textures().clone(),
        allow_self_intersections: false,
    };
    let compose_attachments = vec![
        CharacterPartInput {
            name: "tunic".to_owned(),
            mesh: tunic.mesh().clone(),
            skin: Some(
                tunic
                    .skin_definition()
                    .expect("tunic skin definition")
                    .clone(),
            ),
            rigid_bone_name: None,
            materials: tunic.materials().clone(),
            embedded_textures: tunic.embedded_textures().clone(),
            allow_self_intersections: false,
        },
        CharacterPartInput {
            name: "helmet".to_owned(),
            mesh: helmet.mesh().clone(),
            skin: None,
            rigid_bone_name: Some("head".to_owned()),
            materials: helmet.materials().clone(),
            embedded_textures: helmet.embedded_textures().clone(),
            allow_self_intersections: false,
        },
        CharacterPartInput {
            name: "hair".to_owned(),
            mesh: hair.mesh().clone(),
            skin: None,
            rigid_bone_name: Some("head".to_owned()),
            materials: hair.materials().clone(),
            embedded_textures: hair.embedded_textures().clone(),
            allow_self_intersections: true,
        },
    ];
    let composed_hero = compose_skinned_character(
        &body_part,
        &compose_attachments,
        &ComposeCharacterOptions {
            name: "dressed_ranger_hero".to_owned(),
            atlas_opaque_materials: true,
            atlas_resolution: 256,
            include_ragdoll: true,
            sockets: hero_sockets.clone(),
        },
    )?;
    let compose_ms = compose_start.elapsed().as_secs_f64() * 1_000.0;
    assert_eq!(composed_hero.part_count, 4);
    assert_eq!(composed_hero.draw_calls, 2);
    assert_eq!(composed_hero.opaque_slots, 1);
    assert_eq!(composed_hero.alpha_mask_slots, 1);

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

    // 7b. 1.40 m Stout ally (`stout_scout`, 22-bone HeroBiped) receiving cross-proportion
    //     retargeted `run_cycle` + `sword_slash` clips from the Heroic hero via `retarget_clip`.
    let stout_start = Instant::now();
    let (mut stout_model, _stout_base) = Model::character_base(CharacterBaseOptions {
        archetype: CharacterArchetype::Stout,
        pose: CharacterPose::APose,
        height: 1.40,
        resolution: 22,
        ..CharacterBaseOptions::for_archetype(CharacterArchetype::Stout)
    })?;
    stout_model.synthesize_character_pbr(&CharacterPaintSpec {
        preset: CharacterPaintPreset::ArmoredKnight,
        material_name: "stout_scout_armor".to_owned(),
        resolution: 64,
        seed: 34,
        ..CharacterPaintSpec::default()
    })?;
    let stout_model =
        stout_model.auto_rig_preset(RigPreset::HeroBiped, None, AutoSkinOptions::default())?;
    let hero_def = hero.skin_definition().expect("hero skin definition");
    let stout_def = stout_model
        .skin_definition()
        .expect("stout_scout skin definition");
    let hero_run = hero_def
        .clips
        .iter()
        .find(|c| c.name == "run_cycle")
        .expect("hero run_cycle clip");
    let hero_slash = hero_def
        .clips
        .iter()
        .find(|c| c.name == "sword_slash")
        .expect("hero sword_slash clip");
    let (stout_run, stout_run_report) = retarget_clip(
        &hero_def.bones,
        stout_def,
        hero_run,
        &RetargetOptions::default(),
    )?;
    let (stout_slash, stout_slash_report) = retarget_clip(
        &hero_def.bones,
        stout_def,
        hero_slash,
        &RetargetOptions::default(),
    )?;
    assert_eq!(stout_run_report.matched_bones, 22);
    assert!(
        stout_run_report.root_height_scale < 0.85,
        "expected Stout root_height_scale < 0.85, got {}",
        stout_run_report.root_height_scale
    );
    assert_eq!(stout_slash_report.matched_bones, 22);
    assert!(
        stout_slash_report.root_height_scale < 0.85,
        "expected Stout root_height_scale < 0.85, got {}",
        stout_slash_report.root_height_scale
    );
    let stout_ragdoll = stout_model.fit_ragdoll(RagdollOptions::default())?;
    let mut stout_skinned = stout_model.to_skinned_engine_asset("stout_scout")?;
    stout_skinned.clips = vec![stout_run, stout_slash];
    assert_eq!(stout_skinned.bones.len(), 22);
    assert_eq!(stout_skinned.clips.len(), 2);
    let stout_ms = stout_start.elapsed().as_secs_f64() * 1_000.0;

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
        .add_pack_asset(composed_hero.pack_asset.clone())
        .add_asset(&wolf_asset)
        .add_skinned_asset_extended(&stout_skinned, Some(&stout_ragdoll), &[]);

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
    assert_eq!(idx.assets.len(), 18); // 4 terrain tiles + 7 ruin pieces + 5 hero/gear/wolf + 1 unified 2dc hero + 1 retargeted stout_scout
    assert_eq!(idx.scenes.len(), 2);

    // Verify lazy single-asset streaming (µs) for terrain tile, ruin piece, composed hero, and stout_scout.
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
    let streamed_hero = MoldPack::load_asset_by_name(&pack_bytes, "dressed_ranger_hero")?;
    let hero_stream_us = hero_stream_start.elapsed().as_secs_f64() * 1_000_000.0;
    assert_eq!(streamed_hero.name, "dressed_ranger_hero");
    assert_eq!(streamed_hero.materials.len(), 2);
    assert_eq!(
        streamed_hero
            .skin
            .as_ref()
            .expect("composed hero skin")
            .ragdoll_capsules
            .len(),
        22
    );

    let stout_stream_start = Instant::now();
    let streamed_stout = MoldPack::load_asset_by_name(&pack_bytes, "stout_scout")?;
    let stout_stream_us = stout_stream_start.elapsed().as_secs_f64() * 1_000_000.0;
    assert_eq!(streamed_stout.name, "stout_scout");
    assert_eq!(
        streamed_stout
            .skin
            .as_ref()
            .expect("stout_scout skin")
            .clips
            .len(),
        2
    );

    // 9. Kiln WorldStreamer: lazy camera-driven streaming + 1,000 terrain height queries.
    let streamer_start = Instant::now();
    let mut streamer = WorldStreamer::from_moldpack_bytes(pack_bytes.clone())?;
    let stream_delta = streamer.update_camera([0.0, 0.0, 1.5], 20.0, 40.0)?;
    let streamer_load_ms = streamer_start.elapsed().as_secs_f64() * 1_000.0;
    assert!(stream_delta.loaded.iter().any(|n| n == "tile_0_0"));
    assert!(stream_delta.loaded.iter().any(|n| n == "tile_1_1"));
    assert!(stream_delta.loaded.iter().any(|n| n == "kit_archway"));
    assert!(
        stream_delta
            .loaded
            .iter()
            .any(|n| n == "dressed_ranger_hero")
    );
    assert_eq!(stream_delta.unloaded.len(), 0);

    let terrain_queries: usize = 1_000;
    let mut terrain_height_sum = 0.0_f64;
    let terrain_query_start = Instant::now();
    for i in 0..terrain_queries {
        let u = (i % 32) as f32 / 31.0;
        let v = (i / 32) as f32 / 31.0;
        let x = -7.0 + 14.0 * u;
        let y = -7.0 + 14.0 * v;
        let sample = streamer
            .sample_terrain_height(x, y)
            .expect("terrain height sample inside 2x2 tiles");
        terrain_height_sum += f64::from(sample.height);
    }
    let terrain_query_total_us = terrain_query_start.elapsed().as_secs_f64() * 1_000_000.0;
    let us_per_terrain_sample = terrain_query_total_us / (terrain_queries as f64);
    assert!(terrain_height_sum.is_finite());

    // 10. Kiln zero-allocation CharacterAnimator 1,000-frame runtime harness:
    //     3-sample BlendSpace2D (idle_breathe / walk_cycle / run_cycle) + masked upper-body
    //     sword_slash overlay + live 4-bone apply_look_at (neck/head/eye_l/eye_r) + spring chain +
    //     live terrain-sampled 2-bone foot IK.
    let composed_skin = streamer
        .loaded_asset("dressed_ranger_hero")
        .expect("dressed_ranger_hero streamed")
        .skin
        .clone()
        .expect("dressed_ranger_hero skin");
    let mut anim = CharacterAnimator::from_pack_skin(composed_skin)?;
    assert_eq!(anim.skin_matrices().len(), 22);
    assert_eq!(anim.morph_weights().len(), 3);
    assert_eq!(anim.ragdoll_world_capsules().len(), 22);

    anim.add_blend_space_2d(
        "locomotion",
        vec![
            BlendSpace2DSample {
                clip_name: "idle_breathe".to_owned(),
                coords: [0.0, 0.0],
            },
            BlendSpace2DSample {
                clip_name: "walk_cycle".to_owned(),
                coords: [0.5, 0.0],
            },
            BlendSpace2DSample {
                clip_name: "run_cycle".to_owned(),
                coords: [1.0, 0.0],
            },
        ],
    )?;
    anim.play_blend_space_2d("locomotion", [0.0, 0.0], true)?;

    const UPPER_BODY_MASK: &[&str] = &[
        "spine",
        "chest",
        "neck",
        "head",
        "clavicle_l",
        "arm_l",
        "forearm_l",
        "hand_l",
        "clavicle_r",
        "arm_r",
        "forearm_r",
        "hand_r",
    ];
    anim.play_overlay_clip("sword_slash", UPPER_BODY_MASK, 0.85, true)?;

    anim.add_spring_chain(SpringChainConfig {
        name: "arm_l_cloth".to_owned(),
        bone_names: vec![
            "arm_l".to_owned(),
            "forearm_l".to_owned(),
            "hand_l".to_owned(),
        ],
        stiffness: 18.0,
        damping: 0.20,
        gravity: [0.0, 0.0, -9.81],
        wind: [2.5, 0.8, 0.0],
        max_angle_rad: 0.55,
    })?;
    assert_eq!(anim.spring_chain_count(), 1);

    let leg_rest = mat4_translation(&anim.bone_world_matrix("leg_l").unwrap());
    let shin_rest = mat4_translation(&anim.bone_world_matrix("shin_l").unwrap());
    let foot_rest = mat4_translation(&anim.bone_world_matrix("foot_l").unwrap());
    let upper_len = dist3(leg_rest, shin_rest);
    let lower_len = dist3(shin_rest, foot_rest);
    let max_reach = (upper_len + lower_len) * 0.96;

    let hero_world_xy = [1.2_f32, -0.8_f32];
    let hero_ground_z = streamer
        .sample_terrain_height(hero_world_xy[0], hero_world_xy[1])
        .expect("hero ground sample")
        .height;

    anim.set_morph_weight("smile", 0.35)?;
    let look_cfg = LookAtConfig::default();

    let frames: usize = 1_000;
    let dt = 1.0_f32 / 60.0_f32;
    let mut max_ik_err = 0.0_f32;
    let mut look_bones_min = usize::MAX;
    let mut look_yaw_checksum = 0.0_f64;
    let mut socket_checksum = 0.0_f64;
    let mut capsule_checksum = 0.0_f64;

    let runtime_start = Instant::now();
    for frame in 0..frames {
        let speed = 0.5 + 0.5 * ((frame as f32) * 0.015).sin();
        anim.set_blend_space_coords([speed, 0.0]);
        anim.tick(dt);

        // Live 4-bone head/neck/eye look-at tracking a moving world target.
        let look_target = [
            0.75 * ((frame as f32) * 0.02).sin(),
            2.4,
            1.55 + 0.18 * ((frame as f32) * 0.03).cos(),
        ];
        let look = anim.apply_look_at(look_target, &look_cfg)?;
        look_bones_min = look_bones_min.min(look.bones_affected);
        look_yaw_checksum += f64::from(look.applied_yaw_rad);

        // Sample live terrain height under the stepping foot and feed it straight into 2-bone IK.
        let leg_pos = mat4_translation(&anim.bone_world_matrix("leg_l").unwrap());
        let phase = (frame as f32) * 0.08;
        let stride_y = 0.14 * phase.sin();
        let foot_sample = streamer
            .sample_terrain_height(hero_world_xy[0] + leg_pos[0], hero_world_xy[1] + stride_y)
            .expect("foot terrain sample");
        let terrain_delta_z = (foot_sample.height - hero_ground_z).clamp(-0.18, 0.18);
        let desired_z = (foot_rest[2] + terrain_delta_z)
            .clamp(leg_pos[2] - 0.90 * max_reach, leg_pos[2] - 0.35 * max_reach);
        let desired_offset = [0.0_f32, stride_y, desired_z - leg_pos[2]];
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
    assert_eq!(
        look_bones_min, 4,
        "expected apply_look_at to drive neck, head, eye_l, eye_r (4 bones)"
    );
    assert!(look_yaw_checksum.is_finite());
    assert!(socket_checksum.is_finite());
    assert!(capsule_checksum.is_finite());
    assert_eq!(anim.active_blend_space(), Some("locomotion"));
    assert_eq!(anim.active_overlay_clip(), Some("sword_slash"));

    let total_ms = total_start.elapsed().as_secs_f64() * 1_000.0;

    println!("Primitive Vertical Slice Pack & Kiln Runtime Harness (Phase 34)");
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
        format!("22b 3m 4c 22cap 6sock ({}z 4png)", hero_paint.zones_painted)
    );
    println!(
        "{:<28} {:>10.2}ms {:>36}",
        "4-6. Tunic+Hair+Helmet",
        gear_ms,
        format!("poke=0 hair={}tri helmet=head", hair.triangle_count()?)
    );
    println!(
        "{:<28} {:>10.2}ms {:>36}",
        "6b. Compose 2dc Hero",
        compose_ms,
        format!(
            "{}p -> {}dc ({}op+{}mask) {}tri",
            composed_hero.part_count,
            composed_hero.draw_calls,
            composed_hero.opaque_slots,
            composed_hero.alpha_mask_slots,
            composed_hero.total_triangles
        )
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
        "7b. Stout Scout Retarget",
        stout_ms,
        format!(
            "1.40m 22b 2c scale={:.3}",
            stout_run_report.root_height_scale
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
        "Index & Lazy Stream : inspect_index={:.1} us | tile_1_1={:.1} us | kit_archway={:.1} us | 2dc_hero={:.1} us | stout={:.1} us",
        idx_us, tile_stream_us, ruin_stream_us, hero_stream_us, stout_stream_us
    );
    println!(
        "Kiln WorldStreamer  : update_camera={:.2} ms ({} loaded) | terrain_height={:.3} us/sample (1000q)",
        streamer_load_ms,
        stream_delta.loaded.len(),
        us_per_terrain_sample
    );
    println!(
        "Kiln Runtime (1000f): {:.2} us/frame ({:.2} ms total) | max_ik_err={:.2e} | BS2D+overlay+look_at(4b)+spring+IK",
        us_per_frame,
        runtime_total_us / 1_000.0,
        max_ik_err
    );
    println!("Total End-to-End    : {:.2} ms", total_ms);
    println!("================================================================================");

    Ok(())
}
