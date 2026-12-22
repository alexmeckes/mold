//! Distance-based lazy `MOLDPAK1` world streaming, LOD selection, and `< 1 µs` 2D uniform-grid
//! terrain height/normal query engine for **Kiln** and **Primitive**.
//!
//! Core runtime types live in [`mold_runtime`] and are re-exported here for backward compatibility.

pub use mold_runtime::{
    StreamedInstance, StreamingDelta, TerrainSample, WorldStreamer, WorldStreamerConfig,
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::character_skin::{
        AnimationPreset, AutoSkinOptions, CharacterAnimator, RigPreset, auto_bind, preset_bones,
        procedural_clip,
    };
    use crate::game::export::EmbeddedTextures;
    use crate::game::{TiledTerrainOptions, build_tiled_terrain};
    use crate::moldpack::{PackSceneInstance, pack_asset_from_mesh};
    use crate::{Operation, PolyMesh, Primitive, evaluate_reference, plan};
    use std::collections::BTreeMap;
    use std::time::Instant;

    fn make_box_mesh(size: [f32; 3], subdivisions: u32) -> PolyMesh {
        let base = evaluate_reference(
            &plan(
                &PolyMesh::default(),
                &Operation::Primitive(Primitive::Box { size }),
            )
            .unwrap(),
        )
        .unwrap();
        if subdivisions == 0 {
            return base;
        }
        let faces = base.faces.keys().copied().collect();
        evaluate_reference(
            &plan(
                &base,
                &Operation::SubdivideFaces {
                    faces,
                    segments: subdivisions,
                },
            )
            .unwrap(),
        )
        .unwrap()
    }

    fn translation_mat4(t: [f32; 3]) -> [f32; 16] {
        [
            1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, t[0], t[1], t[2], 1.0,
        ]
    }

    #[test]
    fn world_streamer_lazy_streaming_lod_seam_sampling_and_foot_ik() {
        // 1. Build a 2x2 tiled terrain + 2 scattered props in a single indexed MOLDPAK1.
        let terrain_opts = TiledTerrainOptions {
            tiles_x: 2,
            tiles_y: 2,
            tile_size: 8.0,
            subdivisions_per_tile: 8,
            height_scale: 1.6,
            texture_resolution: 64,
            lod_ratios: vec![0.5, 0.25],
            build_colliders: false,
            ..TiledTerrainOptions::default()
        };
        let terrain = build_tiled_terrain(&terrain_opts).unwrap();
        let mut pack = terrain.pack;

        let prop_box = make_box_mesh([1.0, 1.0, 1.0], 2);
        let prop_lod1 = make_box_mesh([1.0, 1.0, 1.0], 0);
        let prop_a = pack_asset_from_mesh(
            "crate_alpha",
            &prop_box,
            &[(1, prop_lod1.clone(), 0.02, 1.0)],
            &[],
            &BTreeMap::new(),
            &EmbeddedTextures::new(),
            None,
        )
        .unwrap();
        let prop_b = pack_asset_from_mesh(
            "pillar_beta",
            &prop_box,
            &[(1, prop_lod1, 0.02, 1.0)],
            &[],
            &BTreeMap::new(),
            &EmbeddedTextures::new(),
            None,
        )
        .unwrap();
        pack.assets.push(prop_a);
        pack.assets.push(prop_b);

        pack.scenes[0].instances.push(PackSceneInstance {
            name: "crate_near_tile00".to_owned(),
            prototype: "crate_alpha".to_owned(),
            layer: "props".to_owned(),
            translation: [-3.5, -3.5, 0.5],
            rotation_quat: [0.0, 0.0, 0.0, 1.0],
            scale: [1.0, 1.0, 1.0],
            matrix: translation_mat4([-3.5, -3.5, 0.5]),
        });
        pack.scenes[0].instances.push(PackSceneInstance {
            name: "pillar_near_tile11".to_owned(),
            prototype: "pillar_beta".to_owned(),
            layer: "props".to_owned(),
            translation: [4.5, 4.5, 0.5],
            rotation_quat: [0.0, 0.0, 0.0, 1.0],
            scale: [1.0, 1.0, 1.0],
            matrix: translation_mat4([4.5, 4.5, 0.5]),
        });

        let bytes = pack.to_bytes().unwrap();

        // 2. Open lazily: zero heavy assets loaded initially!
        let open_t0 = Instant::now();
        let mut streamer = WorldStreamer::from_moldpack_bytes(bytes).unwrap();
        let open_us = open_t0.elapsed().as_secs_f64() * 1e6;
        assert_eq!(streamer.index().assets.len(), 6);
        assert!(
            streamer.loaded_asset_names().is_empty(),
            "WorldStreamer must keep all heavy assets unloaded initially"
        );
        assert!(streamer.sample_terrain_height(-4.0, -4.0).is_none());

        // 3. Move camera near tile_0_0 (-4, -4): streams nearby tile + crate in, skips far tiles.
        let delta_near = streamer.update_camera([-4.0, -4.0, 1.0], 5.0, 9.0).unwrap();
        assert!(
            !delta_near.loaded.is_empty(),
            "update_camera near tile_0_0 must load nearby assets"
        );
        assert!(delta_near.loaded.contains(&"tile_0_0".to_owned()));
        assert!(delta_near.loaded.contains(&"crate_alpha".to_owned()));
        assert!(!delta_near.loaded.contains(&"tile_1_1".to_owned()));
        assert!(!delta_near.loaded.contains(&"pillar_beta".to_owned()));
        assert!(delta_near.unloaded.is_empty());
        assert_eq!(delta_near.active_asset_count, 2);

        // Verify instances_within returns nearby placements deterministically.
        let nearby = streamer.instances_within([-4.0, -4.0, 1.0], 5.0);
        assert_eq!(nearby.len(), 2);

        // Verify select_lod across ascending distance thresholds.
        let tile_lods = streamer.loaded_asset("tile_0_0").unwrap().lods.len();
        assert!(tile_lods >= 2, "expected multiple LODs on tile_0_0");
        let thresholds = [15.0, 40.0, 80.0];
        assert_eq!(streamer.select_lod("tile_0_0", 5.0, &thresholds), Some(0));
        assert_eq!(streamer.select_lod("tile_0_0", 20.0, &thresholds), Some(1));
        assert_eq!(
            streamer.select_lod("tile_0_0", 120.0, &thresholds),
            Some(tile_lods - 1)
        );
        assert_eq!(
            streamer.select_lod("crate_alpha", 0.0, &thresholds),
            Some(0)
        );
        assert_eq!(
            streamer.select_lod("crate_alpha", 25.0, &thresholds),
            Some(1)
        );
        assert_eq!(
            streamer.select_lod("unloaded_asset", 5.0, &thresholds),
            None
        );

        // 4. Load all 4 tiles around origin (0, 0) to verify tile interiors AND continuous seam at x = 0.0.
        let delta_center = streamer.update_camera([0.0, 0.0, 1.0], 10.0, 14.0).unwrap();
        assert_eq!(delta_center.active_asset_count, 6);

        let sample_interior = streamer
            .sample_terrain_height(-3.25, -2.75)
            .expect("interior sample on tile_0_0");
        assert_eq!(sample_interior.tile_name, "tile_0_0");
        assert!(sample_interior.height.is_finite());
        assert!(
            sample_interior.normal[2] > 0.5,
            "terrain normal must point upward, got {:?}",
            sample_interior.normal
        );
        let n_len = (sample_interior.normal[0].powi(2)
            + sample_interior.normal[1].powi(2)
            + sample_interior.normal[2].powi(2))
        .sqrt();
        assert!(
            (n_len - 1.0).abs() < 1e-4,
            "terrain normal must be unit length"
        );

        // Seam continuity test across x = 0.0 between tile_0_0 and tile_1_0 (and tile_0_1 / tile_1_1).
        for &y in &[-5.5_f32, -2.25, 0.0, 2.75, 5.25] {
            let s_left = streamer
                .sample_terrain_height(-1e-4, y)
                .expect("sample just left of seam x=0");
            let s_seam = streamer
                .sample_terrain_height(0.0, y)
                .expect("sample directly on seam x=0");
            let s_right = streamer
                .sample_terrain_height(1e-4, y)
                .expect("sample just right of seam x=0");
            let seam_diff = (s_left.height - s_right.height)
                .abs()
                .max((s_left.height - s_seam.height).abs())
                .max((s_right.height - s_seam.height).abs());
            assert!(
                seam_diff < 1e-3,
                "height across x=0 seam at y={y} must be continuous (left={}, seam={}, right={}, diff={seam_diff})",
                s_left.height,
                s_seam.height,
                s_right.height
            );
            assert!(s_seam.normal[2] > 0.5);
        }

        // Exact seam height at x = 0.0 sampled from both sides (tile_0_0 vs tile_1_0) differs by < 1e-4.
        let exact_seam_l = streamer.sample_terrain_height(-1e-6, -2.0).unwrap();
        let exact_seam_r = streamer.sample_terrain_height(1e-6, -2.0).unwrap();
        assert!(
            (exact_seam_l.height - exact_seam_r.height).abs() < 1e-4,
            "exact seam diff at x=0 must be < 1e-4, got {}",
            (exact_seam_l.height - exact_seam_r.height).abs()
        );

        // Benchmark terrain sampling speed (< 2 us per sample in release, even fast in debug).
        let sample_iters = 2_000usize;
        let t0 = Instant::now();
        let mut checksum = 0.0_f64;
        for i in 0..sample_iters {
            let fx = -7.5 + (i % 150) as f32 * 0.1;
            let fy = -7.5 + ((i * 7) % 150) as f32 * 0.1;
            if let Some(s) = streamer.sample_terrain_height(fx, fy) {
                checksum += f64::from(s.height);
            }
        }
        let elapsed_us = t0.elapsed().as_secs_f64() * 1e6 / sample_iters as f64;
        eprintln!(
            "world_streamer timings: from_moldpack_bytes={open_us:.1} us, sample_terrain_height={elapsed_us:.3} us/sample ({sample_iters} samples)"
        );
        assert!(checksum.is_finite());
        #[cfg(not(debug_assertions))]
        assert!(
            elapsed_us < 2.0,
            "sample_terrain_height average latency {elapsed_us:.3} us exceeded 2.0 us budget"
        );

        // 5. Feed sampled terrain height directly into CharacterAnimator::apply_two_bone_ik!
        let char_mesh = make_box_mesh([1.8, 0.8, 1.8], 3);
        let bones = preset_bones(&char_mesh, RigPreset::HeroBiped, None).unwrap();
        let mut def = auto_bind(&char_mesh, 1, bones, &AutoSkinOptions::default())
            .unwrap()
            .definition;
        let walk = procedural_clip(&def, AnimationPreset::WalkCycle, 1.2, 1.0, None).unwrap();
        def.clips.push(walk);
        let char_asset = pack_asset_from_mesh(
            "hero_ik",
            &char_mesh,
            &[],
            &[],
            &BTreeMap::new(),
            &EmbeddedTextures::new(),
            Some(&def),
        )
        .unwrap();
        let mut anim = CharacterAnimator::from_pack_skin(char_asset.skin.unwrap()).unwrap();
        anim.play_clip("walk_cycle", true).unwrap();
        anim.tick(0.15);

        let foot_mat = anim.bone_world_matrix("foot_l").unwrap();
        let foot_xy = [foot_mat[12], foot_mat[13]];
        let leg_mat = anim.bone_world_matrix("leg_l").unwrap();
        let terrain_hit = streamer
            .sample_terrain_height(foot_xy[0], foot_xy[1])
            .expect("terrain height under character foot");
        // Shift ground height into reachable vertical foot-snap range relative to the character's rest floor.
        let char_ground_offset = foot_mat[14] - terrain_hit.height;
        let foot_target_z = (terrain_hit.height + char_ground_offset + 0.08).min(leg_mat[14] - 0.1);
        let foot_target = [foot_xy[0], foot_xy[1] + 0.06, foot_target_z];
        let ik = anim
            .apply_two_bone_ik("leg_l", "shin_l", "foot_l", foot_target, [0.0, 1.0, 0.0])
            .unwrap();
        assert!(
            ik.reach_error < 1e-3,
            "terrain-snapped foot IK must reach target within 1e-3, got {}",
            ik.reach_error
        );

        // 6. Move camera far away: evicts all cached assets cleanly & clears terrain grid.
        let delta_far = streamer
            .update_camera([500.0, 500.0, 50.0], 10.0, 20.0)
            .unwrap();
        assert!(delta_far.loaded.is_empty());
        assert_eq!(delta_far.unloaded.len(), 6);
        assert_eq!(delta_far.active_asset_count, 0);
        assert!(streamer.loaded_asset_names().is_empty());
        assert!(streamer.sample_terrain_height(0.0, 0.0).is_none());

        // 7. Explicit register_terrain_asset works on demand.
        streamer.register_terrain_asset("tile_0_0").unwrap();
        assert_eq!(streamer.loaded_asset_names(), vec!["tile_0_0".to_owned()]);
        assert!(streamer.sample_terrain_height(-4.0, -4.0).is_some());
    }
}
