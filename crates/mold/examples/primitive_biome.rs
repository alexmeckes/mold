#![forbid(unsafe_code)]
//! Procedural playable biome & game-asset showcase demonstrating how **Kiln** and **Primitive**
//! embed `crates/mold` directly to materialize zero-parse GPU buffers (`EngineAsset`,
//! `SkinnedEngineAsset`, `EngineScene`) alongside optional `.glb` exports.
//!
//! Run with:
//! `cargo run -p mold --release --example primitive_biome -- [optional/output/dir]`

use mold::prelude::*;
use std::{
    collections::BTreeMap,
    env,
    f32::consts::{PI, TAU},
    fs,
    path::PathBuf,
    time::Instant,
};

struct CrateStage {
    asset: EngineAsset,
    glb_bytes: Vec<u8>,
    elapsed_ms: f64,
}

struct TotemStage {
    skinned: SkinnedEngineAsset,
    glb_bytes: Vec<u8>,
    elapsed_ms: f64,
}

struct BiomeStage {
    scene: EngineScene,
    glb_bytes: Vec<u8>,
    elapsed_ms: f64,
}

fn build_weathered_crate() -> Result<CrateStage> {
    let start = Instant::now();

    let model = Model::box_solid([2.0, 1.6, 1.4])?
        .chamfer_outer_caps(0.12)?
        .auto_smooth(35.0)?
        .smart_uv_unwrap(SmartUvOptions {
            angle_limit_deg: 45.0,
            margin: 0.02,
            ..SmartUvOptions::default()
        })?
        .synthesize_material(
            "hull_paint",
            MaterialSynthOptions {
                preset: MaterialPreset::PaintedMetal,
                resolution: 256,
                wear_amount: 0.55,
                grime_amount: 0.4,
                ..MaterialSynthOptions::default()
            },
        )?
        .fit_collision(AutoCollisionMode::ConvexHull, 1, 32, "weathered_crate")?;

    let asset = model.to_engine_asset("weathered_crate")?;
    let glb_bytes = asset.to_glb_bytes()?;
    let elapsed_ms = start.elapsed().as_secs_f64() * 1_000.0;

    Ok(CrateStage {
        asset,
        glb_bytes,
        elapsed_ms,
    })
}

fn build_swaying_totem() -> Result<TotemStage> {
    let start = Instant::now();

    let rigged = Model::box_solid([1.0, 0.8, 3.2])?
        .subdivide(2)?
        .sculpt_noise(
            SculptNoiseKind::RockFacet,
            0.035,
            2.0,
            3,
            19,
            Some(SculptSymmetry::X),
        )?
        .auto_smooth(45.0)?
        .assign_material_all(
            "totem_stone",
            PbrMaterial::new("totem_stone", [0.46, 0.44, 0.40, 1.0])
                .metallic(0.05)
                .roughness(0.84),
        )?
        .auto_rig_preset(RigPreset::SpineChain, Some(4), AutoSkinOptions::default())?
        .smooth_skin_weights(2, 0.4)?;

    let def = rigged
        .skin_definition()
        .ok_or_else(|| MoldError::InvalidArgument("totem missing skin definition".into()))?;
    if def.bones.len() != 4 {
        return Err(MoldError::InvalidArgument(format!(
            "expected 4 spine-chain bones, got {}",
            def.bones.len()
        )));
    }
    let bone_1 = def.bones[1].name.clone();
    let bone_2 = def.bones[2].name.clone();
    let bone_3 = def.bones[3].name.clone();

    let sway_right = BTreeMap::from([
        (bone_1.clone(), ([0.0, 0.0, 0.0], [0.0, 4.0, 0.0])),
        (bone_2.clone(), ([0.0, 0.0, 0.0], [0.0, 6.0, 0.0])),
        (bone_3.clone(), ([0.0, 0.0, 0.0], [0.0, 4.0, 0.0])),
    ]);
    let sway_left = BTreeMap::from([
        (bone_1, ([0.0, 0.0, 0.0], [0.0, -4.0, 0.0])),
        (bone_2, ([0.0, 0.0, 0.0], [0.0, -6.0, 0.0])),
        (bone_3, ([0.0, 0.0, 0.0], [0.0, -4.0, 0.0])),
    ]);

    let animated = rigged.add_animation_clip(
        "idle_sway",
        vec![
            (0.0, BTreeMap::new()),
            (0.6, sway_right),
            (1.2, BTreeMap::new()),
            (1.8, sway_left),
            (2.4, BTreeMap::new()),
        ],
    )?;

    let skinned = animated.to_skinned_engine_asset("swaying_totem")?;
    assert_eq!(skinned.bones.len(), 4);
    assert_eq!(skinned.joints.len(), skinned.asset.lod0.positions.len());
    assert_eq!(skinned.weights.len(), skinned.asset.lod0.positions.len());

    let glb_bytes = animated.to_skinned_glb_bytes()?;
    let elapsed_ms = start.elapsed().as_secs_f64() * 1_000.0;

    Ok(TotemStage {
        skinned,
        glb_bytes,
        elapsed_ms,
    })
}

fn build_terrain_heightfield() -> Result<Model> {
    const SIZE: [f32; 2] = [30.0, 30.0];
    const DIVS: u32 = 20;

    let grid = (DIVS + 1) as usize;
    let mut heights = Vec::with_capacity(grid * grid);
    for row in 0..grid {
        let v = row as f32 / DIVS as f32;
        for col in 0..grid {
            let u = col as f32 / DIVS as f32;
            // Gentle rolling hills damped near the central glade so the cabin sits cleanly.
            let radial = (u - 0.5).hypot(v - 0.5);
            let glade_damp = (radial * 2.4).clamp(0.15, 1.0);
            let h = glade_damp
                * (0.85 * (u * TAU).sin() * (v * PI).sin()
                    + 0.45 * (v * TAU).cos()
                    + 0.25 * ((u + v) * TAU).sin());
            heights.push(h);
        }
    }

    Model::heightfield(SIZE, [DIVS, DIVS], heights, Some(-2.5))?
        .auto_smooth(35.0)?
        .assign_material_all(
            "glade_meadow",
            PbrMaterial::new("glade_meadow", [0.22, 0.40, 0.16, 1.0]).roughness(0.92),
        )
}

fn build_mossy_boulder() -> Result<Model> {
    Model::box_solid([1.0, 0.9, 0.75])?
        .subdivide(2)?
        .sculpt_noise(SculptNoiseKind::RockFacet, 0.06, 2.2, 3, 7, None)?
        .auto_smooth(45.0)?
        .assign_material_all(
            "mossy_stone",
            PbrMaterial::new("mossy_stone", [0.40, 0.42, 0.36, 1.0]).roughness(0.88),
        )?
        .assign_material_by_normal(
            "boulder_moss",
            [0.0, 0.0, 1.0],
            0.65,
            PbrMaterial::new("boulder_moss", [0.20, 0.36, 0.16, 1.0]).roughness(0.94),
        )
}

fn build_timber_cabin() -> Result<Model> {
    let walls = Model::box_solid([3.6, 2.8, 2.4])?.translate([0.0, 0.0, 1.2])?;
    let roof = Model::building_roof(BuildingRoofParams {
        footprint: RoofFootprint::Rectangle {
            min: [-1.8, -1.4],
            size: [3.6, 2.8],
        },
        style: RoofStyle::Gable,
        eave_height: 2.35,
        pitch: 0.55,
        thickness: 0.30,
        overhang: 0.35,
        material: 0,
    })?;

    walls
        .boolean_union(&roof)?
        .assign_material_all(
            "cabin_timber",
            PbrMaterial::new("cabin_timber", [0.46, 0.29, 0.16, 1.0]).roughness(0.84),
        )?
        .assign_material_by_normal(
            "cabin_shingles",
            [0.0, 0.0, 1.0],
            0.75,
            PbrMaterial::new("cabin_shingles", [0.22, 0.20, 0.19, 1.0]).roughness(0.90),
        )
}

fn build_pine_tree() -> Result<Model> {
    let pine = Model::revolve(
        &[
            [0.0, 0.0],
            [0.22, 0.0],
            [0.18, 1.0],
            [1.15, 1.1],
            [0.42, 2.1],
            [0.88, 2.2],
            [0.26, 3.1],
            [0.58, 3.2],
            [0.0, 4.3],
        ],
        10,
        360.0,
    )?
    .auto_smooth(45.0)?
    .assign_material_all(
        "pine_needles",
        PbrMaterial::new("pine_needles", [0.10, 0.28, 0.12, 1.0]).roughness(0.88),
    )?;

    let trunk_faces: Vec<FaceId> = pine
        .mesh()
        .faces
        .iter()
        .filter_map(|(&fid, face)| {
            let max_z = face
                .vertices
                .iter()
                .map(|v| pine.mesh().vertices[v][2])
                .fold(f32::NEG_INFINITY, f32::max);
            (max_z <= 1.05).then_some(fid)
        })
        .collect();

    pine.assign_material_faces(
        "pine_bark",
        &trunk_faces,
        PbrMaterial::new("pine_bark", [0.34, 0.22, 0.13, 1.0]).roughness(0.90),
    )
}

fn build_primitive_glade() -> Result<BiomeStage> {
    let start = Instant::now();

    let terrain = build_terrain_heightfield()?;
    let boulder = build_mossy_boulder()?;
    let cabin = build_timber_cabin()?;
    let pine = build_pine_tree()?;

    let scene = Scene::new("primitive_glade")
        .set_terrain("terrain", &terrain)?
        .add_asset("cabin", &cabin)?
        .add_asset("boulder", &boulder)?
        .add_asset("pine", &pine)?
        .place_on_terrain(
            "cabin_homestead",
            "cabin",
            "structures",
            [0.0, 0.0],
            [0.0, 0.0, 18.0],
            [1.0, 1.0, 1.0],
            0.10,
        )?
        .add_exclusion_circle([0.0, 0.0], 3.5)
        .scatter_on_terrain(
            "rocks",
            "boulder",
            ScatterOptions {
                seed: 101,
                min_spacing: 2.2,
                max_instances: 16,
                align_to_normal: 0.75,
                scale_range: [0.75, 1.30],
                sink_offset: 0.15,
                ..ScatterOptions::default()
            },
        )?
        .scatter_on_terrain(
            "trees",
            "pine",
            ScatterOptions {
                seed: 202,
                min_spacing: 2.8,
                max_instances: 20,
                align_to_normal: 0.08,
                scale_range: [0.85, 1.25],
                sink_offset: 0.12,
                ..ScatterOptions::default()
            },
        )?;

    let engine_scene = scene.to_engine_scene()?;
    let glb_bytes = scene.to_glb_bytes()?;
    let elapsed_ms = start.elapsed().as_secs_f64() * 1_000.0;

    Ok(BiomeStage {
        scene: engine_scene,
        glb_bytes,
        elapsed_ms,
    })
}

fn format_kib(bytes: usize) -> String {
    format!("{:.1} KiB", bytes as f64 / 1024.0)
}

fn main() -> Result<()> {
    let total_start = Instant::now();

    let crate_stage = build_weathered_crate()?;
    let totem_stage = build_swaying_totem()?;
    let biome_stage = build_primitive_glade()?;

    let total_ms = total_start.elapsed().as_secs_f64() * 1_000.0;

    let biome_unique_verts: usize = biome_stage
        .scene
        .prototypes
        .values()
        .map(|proto| proto.lod0.positions.len())
        .sum();
    let biome_unique_tris: usize = biome_stage
        .scene
        .prototypes
        .values()
        .map(|proto| proto.lod0.triangle_count)
        .sum();

    let mut layer_counts: BTreeMap<&str, usize> = BTreeMap::new();
    for inst in &biome_stage.scene.instances {
        *layer_counts.entry(inst.layer.as_str()).or_default() += 1;
    }

    let total_glb_bytes =
        crate_stage.glb_bytes.len() + totem_stage.glb_bytes.len() + biome_stage.glb_bytes.len();

    println!("Mold Zero-Parse Kiln / Primitive Biome Benchmark");
    println!(
        "=========================================================================================="
    );
    println!(
        "{:<18} {:>8} {:>8} {:>26} {:>12} {:>10}",
        "Asset / Scene", "Verts", "Tris", "Engine Payload", "GLB Size", "Time (ms)"
    );
    println!(
        "------------------------------------------------------------------------------------------"
    );
    println!(
        "{:<18} {:>8} {:>8} {:>26} {:>12} {:>10.2}",
        crate_stage.asset.name,
        crate_stage.asset.lod0.positions.len(),
        crate_stage.asset.lod0.triangle_count,
        format!(
            "{} PBR PNGs, {} collider",
            crate_stage.asset.embedded_textures.len(),
            crate_stage.asset.colliders.len()
        ),
        format_kib(crate_stage.glb_bytes.len()),
        crate_stage.elapsed_ms,
    );
    println!(
        "{:<18} {:>8} {:>8} {:>26} {:>12} {:>10.2}",
        totem_stage.skinned.asset.name,
        totem_stage.skinned.asset.lod0.positions.len(),
        totem_stage.skinned.asset.lod0.triangle_count,
        format!(
            "{} bones, {} clip",
            totem_stage.skinned.bones.len(),
            totem_stage.skinned.clips.len()
        ),
        format_kib(totem_stage.glb_bytes.len()),
        totem_stage.elapsed_ms,
    );
    println!(
        "{:<18} {biome_unique_verts:>8} {biome_unique_tris:>8} {:>26} {:>12} {:>10.2}",
        biome_stage.scene.name,
        format!(
            "{} protos, {} instances",
            biome_stage.scene.prototypes.len(),
            biome_stage.scene.instances.len()
        ),
        format_kib(biome_stage.glb_bytes.len()),
        biome_stage.elapsed_ms,
    );
    println!(
        "------------------------------------------------------------------------------------------"
    );
    println!(
        "{:<18} {:>8} {:>8} {:>26} {:>12} {total_ms:>10.2}",
        "TOTAL",
        crate_stage.asset.lod0.positions.len()
            + totem_stage.skinned.asset.lod0.positions.len()
            + biome_unique_verts,
        crate_stage.asset.lod0.triangle_count
            + totem_stage.skinned.asset.lod0.triangle_count
            + biome_unique_tris,
        "zero glTF parse",
        format_kib(total_glb_bytes),
    );
    println!(
        "=========================================================================================="
    );

    println!("\nStage Details:");
    println!(
        "  [1] weathered_crate: {} embedded PBR textures ({:?}), collider containment={:.1}%",
        crate_stage.asset.embedded_textures.len(),
        crate_stage
            .asset
            .embedded_textures
            .keys()
            .collect::<Vec<_>>(),
        crate_stage.asset.collider_containment.unwrap_or(0.0) * 100.0,
    );
    let bone_names: Vec<&str> = totem_stage
        .skinned
        .bones
        .iter()
        .map(|bone| bone.name.as_str())
        .collect();
    let clip_summary: Vec<String> = totem_stage
        .skinned
        .clips
        .iter()
        .map(|clip| format!("{} ({} keys)", clip.name, clip.keys.len()))
        .collect();
    println!(
        "  [2] swaying_totem: {} EngineBones {bone_names:?}, 1:1 joints/weights ({} verts), clips={clip_summary:?}",
        totem_stage.skinned.bones.len(),
        totem_stage.skinned.joints.len(),
    );
    let (scene_min, scene_max) = biome_stage.scene.bounds;
    println!(
        "  [3] primitive_glade: {} prototypes, {} instanced TRS matrices, layers={layer_counts:?}, bounds=({scene_min:.1?}, {scene_max:.1?})",
        biome_stage.scene.prototypes.len(),
        biome_stage.scene.instances.len(),
    );

    if let Some(out_dir) = env::args().nth(1).map(PathBuf::from) {
        fs::create_dir_all(&out_dir)?;
        let outputs = [
            ("weathered_crate.glb", crate_stage.glb_bytes.as_slice()),
            ("swaying_totem.glb", totem_stage.glb_bytes.as_slice()),
            ("primitive_glade.glb", biome_stage.glb_bytes.as_slice()),
        ];
        println!("\nExported GLB files:");
        for (filename, bytes) in outputs {
            let path = out_dir.join(filename);
            fs::write(&path, bytes)?;
            println!(
                "  {} ({} bytes / {})",
                path.display(),
                bytes.len(),
                format_kib(bytes.len())
            );
        }
    } else {
        println!(
            "\nTip: pass an output directory argument to write weathered_crate.glb, swaying_totem.glb, and primitive_glade.glb."
        );
    }

    Ok(())
}
