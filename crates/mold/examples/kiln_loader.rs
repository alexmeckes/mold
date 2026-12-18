#![forbid(unsafe_code)]
//! Zero-parse **Kiln / Primitive** runtime integration demo using the `MOLDPAK1` binary container.
//!
//! Builds 5 complete game-ready biome assets in pure Rust (`crates/mold`), places them in an
//! instanced [`EngineScene`], packs everything into a single `.moldpack` binary file via
//! [`MoldPackBuilder`], and times zero-parse header inspection + full payload decode & GPU-buffer
//! verification:
//!
//! 1. `river_terrain` — Carved river heightfield with `COLOR_0` terrain splat + 128px `WeatheredStone` PBR maps.
//! 2. `fern_cards` — Alpha-cutout RGBA PNG fern cluster (`AlphaMode::Mask`, `double_sided`).
//! 3. `catenary_chain` — Hanging interlocking catenary chain with 128px `BrushedMetal` PBR maps.
//! 4. `ruin_monolith` — Tapered beveled monolith with snow top-coat + 2 projected 3D PBR decals + `LOD0..LOD2` + `UCX_` convex collider.
//! 5. `guardian` — Sculpted 13-bone biped character with 2 dense morph targets + 2 looping procedural clips.
//!
//! Run with:
//! `cargo run --locked --release -p mold --example kiln_loader -- [optional/output.moldpack]`

use mold::prelude::*;
use std::{collections::BTreeSet, env, fs, path::PathBuf, time::Instant};

fn build_rolling_heights(nx: usize, ny: usize) -> Vec<f32> {
    let mut heights = Vec::with_capacity((nx + 1) * (ny + 1));
    for y in 0..=ny {
        let v = y as f64 / ny as f64;
        for x in 0..=nx {
            let u = x as f64 / nx as f64;
            let h = 1.1
                * (0.55 * (u * std::f64::consts::TAU).sin() * (v * std::f64::consts::PI).sin()
                    + 0.30 * ((2.0 * u + v) * std::f64::consts::PI).cos()
                    + 0.15 * (v * std::f64::consts::TAU).cos());
            heights.push(h as f32);
        }
    }
    heights
}

fn verify_pack_mesh(mesh: &PackMesh, material_count: usize, expect_colors: bool) {
    assert!(!mesh.positions.is_empty(), "{}: empty positions", mesh.name);
    assert_eq!(mesh.positions.len(), mesh.normals.len());
    assert_eq!(mesh.positions.len(), mesh.uvs.len());
    assert_eq!(mesh.positions.len(), mesh.tangents.len());
    if expect_colors {
        assert_eq!(
            mesh.colors.len(),
            mesh.positions.len(),
            "{}: expected 1:1 COLOR_0 buffer",
            mesh.name
        );
    } else {
        assert!(
            mesh.colors.is_empty() || mesh.colors.len() == mesh.positions.len(),
            "{}: invalid COLOR_0 length",
            mesh.name
        );
    }
    assert!(!mesh.indices.is_empty() && mesh.indices.len().is_multiple_of(3));
    let v_count = mesh.positions.len() as u32;
    assert!(mesh.indices.iter().all(|&i| i < v_count));
    assert!(!mesh.submeshes.is_empty());
    let mut cursor = 0u32;
    for sm in &mesh.submeshes {
        assert!((sm.material_index as usize) < material_count);
        assert_eq!(sm.index_offset, cursor);
        assert!(sm.index_count > 0 && sm.index_count.is_multiple_of(3));
        cursor += sm.index_count;
    }
    assert_eq!(cursor as usize, mesh.indices.len());
}

fn main() -> Result<()> {
    let pack_path = env::args()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| env::temp_dir().join("primitive_biome.moldpack"));
    if let Some(parent) = pack_path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }

    let build_start = Instant::now();

    // 1. River terrain: carved river channel + 128px weathered stone PBR + COLOR_0 terrain splat.
    let river_path = vec![[-6.0_f32, -0.8], [0.0, 0.9], [6.0, -0.5]];
    let mut terrain_model = Model::heightfield(
        [16.0, 16.0],
        [12, 12],
        build_rolling_heights(12, 12),
        Some(-2.0),
    )?;
    terrain_model.carve_terrain_path(&CarvePathOptions {
        kind: CarveKind::River,
        points: river_path.clone(),
        width: 2.2,
        bank_falloff: 1.5,
        depth: 0.65,
        target_elevation: None,
        paint_vertex_colors: true,
    })?;
    let mut terrain_model = terrain_model.synthesize_material(
        "river_stone",
        MaterialSynthOptions {
            preset: MaterialPreset::WeatheredStone,
            resolution: 128,
            wear_amount: 0.35,
            grime_amount: 0.45,
            ..MaterialSynthOptions::default()
        },
    )?;
    terrain_model.bake_vertex_colors(&VertexColorOptions {
        mode: VertexColorMode::TerrainSplat,
        path_points: river_path,
        path_half_width: 1.1,
        path_falloff: 1.5,
        ..VertexColorOptions::default()
    })?;
    let river_terrain = terrain_model.to_engine_asset("river_terrain")?;

    // 2. Alpha-cutout fern cards with embedded RGBA PNG.
    let fern_model = Model::foliage_cards(&FoliageCardOptions {
        kind: FoliageCardKind::FernCluster,
        card_count: 4,
        texture_resolution: 128,
        ..FoliageCardOptions::default()
    })?;
    let fern_cards = fern_model.to_engine_asset("fern_cards")?;

    // 3. Hanging catenary chain with brushed metal PBR textures.
    let chain_model = Model::catenary_cable(&CatenaryCableOptions {
        start: [-2.0, 0.0, 2.0],
        end: [2.0, 0.0, 2.0],
        sag: 0.55,
        style: CableStyle::ChainLinks,
        ..CatenaryCableOptions::default()
    })?
    .synthesize_material(
        "chain_metal",
        MaterialSynthOptions {
            preset: MaterialPreset::BrushedMetal,
            resolution: 128,
            ..MaterialSynthOptions::default()
        },
    )?;
    let catenary_chain = chain_model.to_engine_asset("catenary_chain")?;

    // 4. Snow-coated decaled monolith with 2 simplified LODs + UCX_ convex collider.
    let monolith_model = Model::sketch_extrude(
        ProfileShape::RoundedRectangle {
            center: [0.0, 0.0],
            size: [1.5, 1.1],
            radius: 0.15,
            segments: 4,
        },
        vec![],
        3.0,
    )?
    .chamfer_outer_caps(0.09)?
    .taper_z(0.76)?
    .auto_smooth(35.0)?
    .smart_uv_unwrap(SmartUvOptions {
        angle_limit_deg: 45.0,
        margin: 0.02,
        ..SmartUvOptions::default()
    })?
    .synthesize_material(
        "ruin_monolith_stone",
        MaterialSynthOptions {
            preset: MaterialPreset::WeatheredStone,
            resolution: 128,
            wear_amount: 0.48,
            grime_amount: 0.38,
            top_coat: Some(TopCoatKind::Snow),
            top_coat_amount: 0.70,
            top_coat_threshold: 0.35,
            decals: vec![
                DecalSpec {
                    kind: DecalKind::CarvedRune,
                    position: [0.0, 0.48, 1.5],
                    normal: [0.0, 1.0, 0.0],
                    radius: 0.42,
                    depth: 0.75,
                    opacity: 1.0,
                    color: Some([0.22, 0.85, 0.96]),
                    ..DecalSpec::default()
                },
                DecalSpec {
                    kind: DecalKind::CrackImpact,
                    position: [0.65, 0.0, 1.3],
                    normal: [1.0, 0.0, 0.0],
                    radius: 0.38,
                    depth: 0.70,
                    opacity: 0.92,
                    ..DecalSpec::default()
                },
            ],
            ..MaterialSynthOptions::default()
        },
    )?
    .generate_lods(&[0.5, 0.25], LodMethod::Qem)?
    .fit_collision(AutoCollisionMode::ConvexHull, 1, 32, "ruin_monolith")?;
    let ruin_monolith = monolith_model.to_engine_asset("ruin_monolith")?;

    // 5. Rigged + 2-morph + 2-clip animated Guardian character.
    let mut guardian_model = Model::box_solid([1.2, 0.8, 2.0])?
        .subdivide(2)?
        .sculpt_noise(
            SculptNoiseKind::RockFacet,
            0.02,
            2.0,
            3,
            27,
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
    guardian_model
        .add_procedural_morph_target(MorphPreset::Inflate, "battle_swell", 0.22)?
        .add_procedural_morph_target(MorphPreset::BulgeCenter, "chest_heave", 0.18)?
        .add_procedural_clip(AnimationPreset::IdleBreathe, 2.0, 0.85, None)?
        .add_procedural_clip(AnimationPreset::WalkCycle, 1.2, 0.70, None)?;
    let guardian = guardian_model.to_skinned_engine_asset("guardian")?;

    // 6. Instanced EngineScene placing terrain, monoliths, ferns, and hanging chain.
    let engine_scene = Scene::new("primitive_biome")
        .set_terrain("river_terrain", &terrain_model)?
        .add_asset("ruin_monolith", &monolith_model)?
        .add_asset("fern_cards", &fern_model)?
        .add_asset("catenary_chain", &chain_model)?
        .place_on_terrain(
            "monolith_north",
            "ruin_monolith",
            "landmarks",
            [0.0, 4.0],
            [0.0, 0.0, 15.0],
            [1.0, 1.0, 1.0],
            0.05,
        )?
        .place_on_terrain(
            "monolith_south",
            "ruin_monolith",
            "landmarks",
            [-3.5, -3.5],
            [0.0, 0.0, -30.0],
            [0.85, 0.85, 0.90],
            0.05,
        )?
        .place(
            "chain_span",
            "catenary_chain",
            "props",
            [0.0, 0.0, 1.8],
            [0.0, 0.0, 0.0],
            [1.0, 1.0, 1.0],
        )?
        .add_exclusion_circle([0.0, 4.0], 2.0)
        .scatter_on_terrain(
            "foliage",
            "fern_cards",
            ScatterOptions {
                seed: 27,
                min_spacing: 2.2,
                max_instances: 8,
                align_to_normal: 0.4,
                sink_offset: 0.02,
                ..ScatterOptions::default()
            },
        )?
        .to_engine_scene()?;

    // 7. Pack everything into one deterministic MOLDPAK1 binary file.
    let mut builder = MoldPackBuilder::new();
    builder
        .add_asset(&river_terrain)
        .add_asset(&fern_cards)
        .add_asset(&catenary_chain)
        .add_asset(&ruin_monolith)
        .add_skinned_asset(&guardian)
        .add_scene(&engine_scene);

    let pack_bytes_written = builder.write_file(&pack_path)?;
    let build_ms = build_start.elapsed().as_secs_f64() * 1_000.0;

    // 8. Kiln runtime zero-parse load: inspect header + verify checksum & decode buffers.
    let raw_bytes = fs::read(&pack_path)?;
    assert_eq!(raw_bytes.len(), pack_bytes_written);
    assert_eq!(&raw_bytes[0..8], MOLDPAK_MAGIC);

    let inspect_start = Instant::now();
    let header = MoldPack::inspect_header(&raw_bytes)?;
    let inspect_us = inspect_start.elapsed().as_secs_f64() * 1_000_000.0;

    let file_header = inspect_moldpack(&pack_path)?;
    assert_eq!(file_header, header);
    assert_eq!(header.version, MOLDPAK_VERSION);
    assert_eq!(header.flags, MOLDPAK_FLAG_INDEXED);
    assert_eq!(header.asset_count, 5);
    assert_eq!(header.scene_count, 1);

    let index_start = Instant::now();
    let index = MoldPack::inspect_index(&raw_bytes)?;
    let index_us = index_start.elapsed().as_secs_f64() * 1_000_000.0;
    assert_eq!(index.header, header);
    assert_eq!(index.assets.len(), 5);
    assert_eq!(index.scenes.len(), 1);

    let lazy_start = Instant::now();
    let lazy_guardian = MoldPack::load_asset_by_name(&raw_bytes, "guardian")?;
    let lazy_us = lazy_start.elapsed().as_secs_f64() * 1_000_000.0;

    let decode_start = Instant::now();
    let decoded = MoldPack::from_bytes(&raw_bytes)?;
    let decode_ms = decode_start.elapsed().as_secs_f64() * 1_000.0;

    let full_guardian = decoded
        .assets
        .iter()
        .find(|a| a.name == "guardian")
        .expect("missing full-decoded guardian");
    assert_eq!(
        &lazy_guardian, full_guardian,
        "lazy-loaded guardian must match full-decoded guardian bit-for-bit"
    );

    assert_eq!(decoded.assets.len(), 5);
    assert_eq!(decoded.scenes.len(), 1);

    let asset_names: BTreeSet<&str> = decoded.assets.iter().map(|a| a.name.as_str()).collect();
    let mut total_verts = 0usize;
    let mut total_tris = 0usize;
    let mut total_textures = 0usize;
    let mut total_bones = 0usize;
    let mut total_morphs = 0usize;
    let mut total_clips = 0usize;

    for asset in &decoded.assets {
        assert!(!asset.lods.is_empty(), "{}: missing LOD0", asset.name);
        let expect_colors = asset.name == "river_terrain";
        for (idx, lod) in asset.lods.iter().enumerate() {
            verify_pack_mesh(lod, asset.materials.len(), expect_colors && idx == 0);
            total_verts += lod.positions.len();
            total_tris += lod.indices.len() / 3;
        }
        total_textures += asset.textures.len();
        for col in &asset.colliders {
            assert!(!col.positions.is_empty());
            assert_eq!(col.positions.len(), col.normals.len());
            assert!(!col.indices.is_empty() && col.indices.len().is_multiple_of(3));
        }
        match asset.name.as_str() {
            "river_terrain" => {
                assert_eq!(asset.textures.len(), 4);
                assert_eq!(asset.lods[0].colors.len(), asset.lods[0].positions.len());
            }
            "fern_cards" => {
                assert_eq!(asset.textures.len(), 1);
                assert_eq!(asset.materials[0].alpha_mode, Some(AlphaMode::Mask));
                assert!(asset.materials[0].double_sided);
            }
            "catenary_chain" => {
                assert_eq!(asset.textures.len(), 4);
            }
            "ruin_monolith" => {
                assert_eq!(asset.lods.len(), 3);
                assert_eq!(asset.colliders.len(), 1);
                assert_eq!(asset.textures.len(), 4);
            }
            "guardian" => {
                let skin = asset.skin.as_ref().expect("guardian must include PackSkin");
                assert_eq!(skin.bones.len(), 13);
                assert_eq!(skin.joints.len(), asset.lods[0].positions.len());
                assert_eq!(skin.weights.len(), asset.lods[0].positions.len());
                assert_eq!(skin.morph_targets.len(), 2);
                assert_eq!(skin.clips.len(), 2);
                total_bones += skin.bones.len();
                total_morphs += skin.morph_targets.len();
                total_clips += skin.clips.len();
            }
            other => panic!("unexpected asset in decoded pack: {other}"),
        }
    }

    let scene = &decoded.scenes[0];
    assert_eq!(scene.name, "primitive_biome");
    assert!(!scene.instances.is_empty());
    for inst in &scene.instances {
        assert!(
            asset_names.contains(inst.prototype.as_str()),
            "scene instance '{}' references unknown prototype '{}'",
            inst.name,
            inst.prototype
        );
        assert!(inst.matrix.iter().all(|v| v.is_finite()));
    }

    println!("Kiln / Primitive Zero-Parse MOLDPAK1 Loader Summary");
    println!("============================================================================");
    println!("Pack Path      : {}", pack_path.display());
    println!(
        "Header         : MOLDPAK1 v{} (flags={:#x}) | assets={} | scenes={} | hash={:#018x}",
        header.version, header.flags, header.asset_count, header.scene_count, header.content_hash
    );
    println!(
        "Timings        : build={build_ms:.2} ms | pack={:.1} KiB | header={inspect_us:.2} us | index={index_us:.2} us | lazy(guardian)={lazy_us:.2} us | full={decode_ms:.3} ms",
        raw_bytes.len() as f64 / 1024.0
    );
    println!(
        "GPU Payload    : verts={total_verts} | tris={total_tris} | textures={total_textures} | bones={total_bones} | morphs={total_morphs} | clips={total_clips} | instances={}",
        scene.instances.len()
    );
    println!("----------------------------------------------------------------------------");
    println!(
        "Streaming Index ({} assets, {} scene — zero mesh/PNG decode):",
        index.assets.len(),
        index.scenes.len()
    );
    for entry in &index.assets {
        println!(
            "  [asset #{}] {:<16} offset={:>8} B  len={:>8} B",
            entry.index, entry.name, entry.byte_offset, entry.byte_len
        );
    }
    for entry in &index.scenes {
        println!(
            "  [scene #{}] {:<16} offset={:>8} B  len={:>8} B",
            entry.index, entry.name, entry.byte_offset, entry.byte_len
        );
    }
    println!("----------------------------------------------------------------------------");
    println!(
        "{:<16} {:>7} {:>7} {:>6} {:>5} {:>4} {:>4} {:>16}",
        "Asset", "Verts", "Tris", "COLOR0", "LODs", "UCX", "PNG", "Skin"
    );
    for asset in &decoded.assets {
        let lod0 = &asset.lods[0];
        let skin_desc = match &asset.skin {
            Some(s) => format!(
                "{}b/{}m/{}c",
                s.bones.len(),
                s.morph_targets.len(),
                s.clips.len()
            ),
            None => "-".to_owned(),
        };
        println!(
            "{:<16} {:>7} {:>7} {:>6} {:>5} {:>4} {:>4} {:>16}",
            asset.name,
            lod0.positions.len(),
            lod0.indices.len() / 3,
            if lod0.colors.is_empty() { "no" } else { "yes" },
            asset.lods.len(),
            asset.colliders.len(),
            asset.textures.len(),
            skin_desc
        );
    }
    println!("============================================================================");

    Ok(())
}
