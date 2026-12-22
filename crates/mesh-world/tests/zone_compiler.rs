use mesh_model::game::{ModularKitOptions, ModularPieceKind, build_modular_kit};
use mesh_model::moldpack::{
    MOLDPAK_FLAG_COMPRESSED_TEXTURES, MOLDPAK_FLAG_INDEXED, MOLDPAK_FLAG_WORLD_PHYSICS_NAV,
    MemoryPackSource, MoldPack,
};
use mesh_world::{
    SocketSnapSpec, TerrainFoundationSpec, TerrainRoadSpec, TrimSheetSpec, ZoneManifest,
    ZonePoiSpec, ZoneSightlineSpec, ZoneStructurePlacement, auto_assign_architectural_bands,
    compile_zone, unwrap_to_trim_sheet,
};
use mold_runtime::{WorldStreamer, WorldStreamerConfig};
use std::collections::BTreeSet;

#[test]
fn trim_sheet_multi_piece_modular_kit_shares_one_material_zero_bleed_and_is_deterministic() {
    let spec = TrimSheetSpec::medieval_stone_kit();
    spec.validate().unwrap();

    let kit = build_modular_kit(&ModularKitOptions {
        pieces: vec![
            ModularPieceKind::Wall,
            ModularPieceKind::Archway,
            ModularPieceKind::Pillar,
            ModularPieceKind::Stairs,
        ],
        texture_resolution: 64,
        ..ModularKitOptions::default()
    })
    .unwrap();
    assert_eq!(kit.pieces.len(), 4);

    let mut material_slots = BTreeSet::new();
    for piece in &kit.pieces {
        let bands = auto_assign_architectural_bands(&piece.mesh, &spec);
        let (unwrapped_a, rep_a) =
            unwrap_to_trim_sheet(&piece.mesh, &spec, &bands, "ashlar_wall").unwrap();
        let (unwrapped_b, rep_b) =
            unwrap_to_trim_sheet(&piece.mesh, &spec, &bands, "ashlar_wall").unwrap();

        // Bit-exact determinism across runs.
        assert_eq!(unwrapped_a, unwrapped_b);
        assert_eq!(rep_a, rep_b);
        assert_eq!(rep_a.max_v_bleed, 0.0);
        assert_eq!(rep_a.material_slot, 0);
        assert_eq!(rep_a.unwrapped_faces, piece.mesh.faces.len());

        // Every face shares slot 0 and every corner V lies strictly inside its assigned band.
        for (&fid, face) in &unwrapped_a.faces {
            material_slots.insert(face.material);
            let band_name = bands.get(&fid).map(String::as_str).unwrap_or("ashlar_wall");
            let band = spec.band(band_name).unwrap();
            let (v_lo, v_hi) = band.padded_v_range();
            for &[u, v] in &face.corner_uvs {
                assert!(u.is_finite() && v.is_finite());
                assert!(
                    v >= v_lo - 1e-6 && v <= v_hi + 1e-6,
                    "piece {} face {:?} band '{}' V={v} escaped [{v_lo}..{v_hi}]",
                    piece.name,
                    fid,
                    band.name
                );
            }
        }
    }
    assert_eq!(material_slots, BTreeSet::from([0u32]));
}

#[test]
fn terrain_road_and_foundation_carving_reflected_in_heightfield_and_trimesh_bvh() {
    let mut manifest = ZoneManifest {
        name: "carved_valley".to_owned(),
        compress_textures_ktx2: false,
        hlod: None,
        impostor: None,
        ..ZoneManifest::default()
    };
    manifest.terrain.width = 20.0;
    manifest.terrain.depth = 20.0;
    manifest.terrain.subdivisions_x = 20;
    manifest.terrain.subdivisions_y = 20;
    manifest.terrain.height_scale = 0.0;
    manifest.terrain.base_elevation = 1.0;
    manifest.terrain.roads = vec![TerrainRoadSpec {
        name: "sunken_road".to_owned(),
        points: vec![[-8.0, 0.0], [8.0, 0.0]],
        width: 3.0,
        depth: 0.6,
        bank_falloff: 1.0,
    }];
    manifest.terrain.foundations = vec![TerrainFoundationSpec {
        name: "keep_pad".to_owned(),
        center: [0.0, 6.0],
        half_extents: [3.0, 2.5],
        elevation: 2.0,
        blend_radius: 1.0,
    }];

    let compiled = compile_zone(&manifest).unwrap();
    let bvh = &compiled.world_data.trimesh_bvhs["carved_valley"];

    // Raycast straight down onto the carved road (expected Z ~= 1.0 - 0.6 = 0.4).
    let road_hit = bvh
        .raycast([0.0, 0.0, 10.0], [0.0, 0.0, -1.0], 20.0)
        .expect("road raycast hit");
    assert!(
        (road_hit.position[2] - 0.4).abs() < 0.08,
        "expected carved road z ~ 0.4, got {}",
        road_hit.position[2]
    );

    // Raycast straight down onto the raised foundation pad (expected Z ~= 2.0).
    let pad_hit = bvh
        .raycast([0.0, 6.0, 10.0], [0.0, 0.0, -1.0], 20.0)
        .expect("foundation raycast hit");
    assert!(
        (pad_hit.position[2] - 2.0).abs() < 0.08,
        "expected foundation pad z ~ 2.0, got {}",
        pad_hit.position[2]
    );

    // Raycast on uncarved terrain away from both (expected Z ~= 1.0).
    let plain_hit = bvh
        .raycast([0.0, -7.0, 10.0], [0.0, 0.0, -1.0], 20.0)
        .expect("plain raycast hit");
    assert!(
        (plain_hit.position[2] - 1.0).abs() < 0.08,
        "expected base terrain z ~ 1.0, got {}",
        plain_hit.position[2]
    );
}

#[test]
fn socket_snapped_archway_and_walls_align_flush_with_zero_gap() {
    let mut manifest = ZoneManifest {
        name: "snapped_gate".to_owned(),
        compress_textures_ktx2: false,
        hlod: None,
        impostor: None,
        ..ZoneManifest::default()
    };
    manifest.terrain.height_scale = 0.0;
    manifest.modular_kit.grid_size = 2.4;
    manifest.structures = vec![
        ZoneStructurePlacement {
            id: "gate".to_owned(),
            piece: ModularPieceKind::Archway,
            position: [0.0, 0.0, 0.0],
            yaw_deg: 0.0,
            ground_to_terrain: true,
            snap_to: None,
        },
        ZoneStructurePlacement {
            id: "wall_east".to_owned(),
            piece: ModularPieceKind::Wall,
            position: [0.0, 0.0, 0.0],
            yaw_deg: 0.0,
            ground_to_terrain: true,
            snap_to: Some(SocketSnapSpec {
                target_id: "gate".to_owned(),
                target_socket: "east".to_owned(),
                self_socket: "west".to_owned(),
                offset: [0.0, 0.0, 0.0],
            }),
        },
        ZoneStructurePlacement {
            id: "wall_west".to_owned(),
            piece: ModularPieceKind::Wall,
            position: [0.0, 0.0, 0.0],
            yaw_deg: 0.0,
            ground_to_terrain: true,
            snap_to: Some(SocketSnapSpec {
                target_id: "gate".to_owned(),
                target_socket: "west".to_owned(),
                self_socket: "east".to_owned(),
                offset: [0.0, 0.0, 0.0],
            }),
        },
    ];

    let compiled = compile_zone(&manifest).unwrap();
    let resolved = &compiled.report.resolved_structures;
    assert_eq!(resolved.len(), 3);
    // Gate at x=0, wall_east snapped flush at x=+2.4, wall_west at x=-2.4.
    assert!((resolved[1].translation[0] - 2.4).abs() < 1e-4);
    assert!(resolved[1].translation[1].abs() < 1e-4);
    assert!((resolved[2].translation[0] + 2.4).abs() < 1e-4);
    assert!(resolved[2].translation[1].abs() < 1e-4);
    assert_eq!(resolved[1].snapped_to.as_deref(), Some("gate"));
    assert_eq!(resolved[2].snapped_to.as_deref(), Some("gate"));
}

#[test]
fn compile_zone_ribstone_reach_roundtrips_moldpack_world_streamer_and_stage_a_validation() {
    let manifest = ZoneManifest::ribstone_reach_sample();
    let compiled_a = compile_zone(&manifest).unwrap();
    let compiled_b = compile_zone(&manifest).unwrap();

    // Bit-exact deterministic MOLDPAK1 output.
    assert_eq!(compiled_a.pack_bytes, compiled_b.pack_bytes);
    assert_eq!(compiled_a.report, compiled_b.report);

    let expected_flags =
        MOLDPAK_FLAG_INDEXED | MOLDPAK_FLAG_WORLD_PHYSICS_NAV | MOLDPAK_FLAG_COMPRESSED_TEXTURES;
    assert_eq!(
        compiled_a.report.pack_flags & expected_flags,
        expected_flags
    );
    assert!(compiled_a.report.bvh_triangles > 0);
    assert!(compiled_a.report.navmesh_polys > 0);
    assert_eq!(compiled_a.report.off_mesh_link_count, 1);
    assert!(compiled_a.report.hlod_triangles.is_some());
    assert!(compiled_a.report.impostor_atlas_size.is_some());
    assert!(compiled_a.report.compressed_texture_count > 0);
    assert_eq!(
        compiled_a.report.trim_sheet_material_slots,
        BTreeSet::from([0u32])
    );
    assert!(compiled_a.report.scatter_instances > 0);
    assert!(
        compiled_a.report.validation.passed,
        "Ribstone Reach sample must pass Stage-A validation: {:?}",
        compiled_a.report.validation.errors
    );

    // Verify lazy MoldPackIndex + WorldStreamer + WorldPhysicsNav + KTX2 streaming roundtrip.
    let mut source = MemoryPackSource::new(compiled_a.pack_bytes.clone());
    let index = MoldPack::inspect_index_from_source(&mut source).unwrap();
    assert!(index.world_physics_nav());
    assert!(index.compressed_textures());
    assert_eq!(index.scenes.len(), 1);
    assert_eq!(index.scenes[0].name, "ribstone_reach");

    let world = MoldPack::load_world_data_from_source(&mut source).unwrap();
    assert!(world.trimesh_bvhs.contains_key("ribstone_reach"));
    assert!(world.navmeshes.contains_key("ribstone_reach"));
    let compressed = MoldPack::load_compressed_textures_from_source(&mut source).unwrap();
    assert_eq!(compressed.len(), compiled_a.report.compressed_texture_count);

    let mut streamer = WorldStreamer::from_moldpack_bytes(compiled_a.pack_bytes.clone()).unwrap();
    let cfg = WorldStreamerConfig::default();
    let delta = streamer
        .update_camera([0.0, 0.0, 0.0], cfg.load_radius, cfg.unload_radius)
        .unwrap();
    assert!(!delta.loaded.is_empty());

    // Confirm wind vertex colors were baked onto pine scatter asset.
    let pine = compiled_a
        .pack
        .assets
        .iter()
        .find(|a| a.name == "scatter_pine_tree")
        .expect("pine scatter asset present");
    assert!(!pine.lods[0].colors.is_empty());
}

#[test]
fn stage_a_validation_rejects_walled_off_poi_and_blocked_sightline() {
    let mut manifest = ZoneManifest {
        name: "sealed_box_test".to_owned(),
        compress_textures_ktx2: false,
        hlod: None,
        impostor: None,
        ..ZoneManifest::default()
    };
    manifest.terrain.width = 16.0;
    manifest.terrain.depth = 16.0;
    manifest.terrain.subdivisions_x = 16;
    manifest.terrain.subdivisions_y = 16;
    manifest.terrain.height_scale = 0.0;
    manifest.modular_kit.grid_size = 4.0;
    manifest.modular_kit.wall_height = 3.0;
    manifest.modular_kit.wall_thickness = 0.5;

    // Build a completely sealed 4x4m square enclosure centered at (0, 3) with 4 solid walls.
    manifest.structures = vec![
        ZoneStructurePlacement {
            id: "south_wall".to_owned(),
            piece: ModularPieceKind::Wall,
            position: [0.0, 1.0, 0.0],
            yaw_deg: 0.0,
            ground_to_terrain: true,
            snap_to: None,
        },
        ZoneStructurePlacement {
            id: "north_wall".to_owned(),
            piece: ModularPieceKind::Wall,
            position: [0.0, 5.0, 0.0],
            yaw_deg: 0.0,
            ground_to_terrain: true,
            snap_to: None,
        },
        ZoneStructurePlacement {
            id: "west_wall".to_owned(),
            piece: ModularPieceKind::Wall,
            position: [-2.0, 3.0, 0.0],
            yaw_deg: 90.0,
            ground_to_terrain: true,
            snap_to: None,
        },
        ZoneStructurePlacement {
            id: "east_wall".to_owned(),
            piece: ModularPieceKind::Wall,
            position: [2.0, 3.0, 0.0],
            yaw_deg: 90.0,
            ground_to_terrain: true,
            snap_to: None,
        },
    ];
    manifest.validation.entry_anchor = [0.0, -4.0, 0.0];
    manifest.validation.points_of_interest = vec![ZonePoiSpec {
        name: "trapped_boss".to_owned(),
        kind: "boss".to_owned(),
        position: [0.0, 3.0, 0.0],
        require_reachable: true,
    }];
    manifest.validation.sightlines = vec![ZoneSightlineSpec {
        name: "blocked_by_south_wall".to_owned(),
        from: [0.0, -4.0, 0.0],
        to: [0.0, 3.0, 0.0],
        eye_height: 1.5,
        must_be_clear: true,
    }];

    let sealed = compile_zone(&manifest).unwrap();
    assert!(!sealed.report.validation.passed);
    assert!(!sealed.report.validation.poi_checks[0].reachable);
    assert!(!sealed.report.validation.sightline_checks[0].clear);
    assert!(!sealed.report.validation.sightline_checks[0].passed);

    // Replace the south wall with an open Archway -> BOTH reachability and sightline now PASS!
    manifest.structures[0].piece = ModularPieceKind::Archway;
    let opened = compile_zone(&manifest).unwrap();
    assert!(
        opened.report.validation.passed,
        "opening doorway should pass Stage-A validation: {:?}",
        opened.report.validation.errors
    );
    assert!(opened.report.validation.poi_checks[0].reachable);
    assert!(opened.report.validation.sightline_checks[0].clear);
}
