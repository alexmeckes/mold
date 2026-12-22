use mesh_model::character_skin::{RigPreset, verify_skinned_glb};
use mesh_model::export_checks::check_glb_bytes;
use mesh_model::game::{
    CharacterArchetype, CharacterBaseOptions, RemixOptions, RemixTextureCompression, RemixUvMode,
    build_character_base, remix_mesh,
};
use mesh_model::moldpack::{MOLDPAK_FLAG_COMPRESSED_TEXTURES, MoldPack, PackTextureFormat};
use mesh_model::{
    FaceId, Operation, PolyMesh, Primitive, evaluate_reference, game, plan_and_evaluate, validate,
};

fn make_sculpted_prop_high_poly() -> PolyMesh {
    let base = evaluate_reference(
        &game::plan(
            &PolyMesh::default(),
            &game::GameOperation::Create {
                surface: game::Surface::QuadSphere {
                    radii: [1.0, 0.85, 1.15],
                    divisions: 6,
                },
                origin: [0.0, 0.0, 0.0],
                material: 0,
            },
        )
        .expect("plan quad sphere"),
    )
    .expect("eval quad sphere");

    let all_faces: Vec<FaceId> = base.faces.keys().copied().collect();
    evaluate_reference(
        &game::plan(
            &base,
            &game::GameOperation::Edit {
                faces: all_faces,
                edit: game::Edit::SculptNoise {
                    noise_kind: game::SculptNoiseKind::RockFacet,
                    amplitude: 0.14,
                    frequency: 2.8,
                    octaves: 3,
                    lacunarity: 2.0,
                    gain: 0.5,
                    seed: 7,
                    symmetry: None,
                    center: None,
                    radius: None,
                },
            },
        )
        .expect("plan sculpt noise"),
    )
    .expect("eval sculpt noise")
}

#[test]
fn remix_prop_voxel_repair_lscm_bake_vhacd_lods_ktx2_bc7_roundtrip() {
    let high_poly = make_sculpted_prop_high_poly();
    let opts = RemixOptions {
        asset_name: "weathered_boulder".into(),
        repair_voxel_resolution: Some(14),
        target_triangles: Some(240),
        quad_retopo: false,
        uv_mode: RemixUvMode::Lscm,
        bake_maps: true,
        bake_resolution: 64,
        bake_ao_samples: 4,
        auto_rig_preset: None,
        lod_ratios: vec![0.5, 0.25],
        build_vhacd_colliders: true,
        texture_compression: RemixTextureCompression::Ktx2Bc7,
        ..RemixOptions::default()
    };

    let remixed = remix_mesh(&high_poly, &opts).expect("remix sculpted prop");
    validate(&remixed.mesh).expect("remixed low-poly must pass validate()");

    assert!(remixed.report.repaired_via_voxel);
    assert!(
        remixed.report.output_triangles <= 260,
        "expected simplified low-poly <= 260 tris, got {}",
        remixed.report.output_triangles
    );
    assert!(remixed.report.baked_maps_count >= 5);
    assert_eq!(remixed.report.bake_resolution, 64);
    assert!(remixed.report.uv_coverage > 0.1);
    assert_eq!(remixed.lods.len(), 2);
    assert!(remixed.lods[1].triangle_count < remixed.lods[0].triangle_count);
    assert!(!remixed.colliders.is_empty());

    // Verify MOLDPAK1 archive carries KTX2 BC7/BC5/BC4 compressed textures and roundtrips cleanly.
    let header = MoldPack::inspect_header(&remixed.moldpack_bytes).expect("inspect moldpack");
    assert_ne!(header.flags & MOLDPAK_FLAG_COMPRESSED_TEXTURES, 0);
    let (pack, compressed) = MoldPack::from_bytes_with_compressed_textures(&remixed.moldpack_bytes)
        .expect("decode moldpack with compressed textures");
    assert_eq!(pack.assets.len(), 1);
    assert_eq!(pack.assets[0].name, "weathered_boulder");
    assert_eq!(pack.assets[0].lods.len(), 3); // LOD0 + 2 generated LODs
    assert_eq!(pack.assets[0].colliders.len(), remixed.colliders.len());
    assert!(compressed.len() >= 3);
    assert!(
        compressed
            .iter()
            .any(|t| t.format == PackTextureFormat::Ktx2Bc7Srgb),
        "expected KTX2 BC7 sRGB albedo in MOLDPAK1"
    );
    assert!(
        compressed
            .iter()
            .any(|t| t.format == PackTextureFormat::Ktx2Bc5),
        "expected KTX2 BC5 tangent normal in MOLDPAK1"
    );

    // Verify exported GLB passes strict glTF 2.0 validation.
    let glb_check = check_glb_bytes(&remixed.glb_bytes).expect("check glb");
    assert_eq!(glb_check["ok"], serde_json::json!(true), "{glb_check}");

    println!(
        "Remix prop: {} -> {} tris, {} maps, {} LODs, {} VHACD hulls, MOLDPAK={}B (VRAM {:.2}x), GLB={}B",
        remixed.report.input_triangles,
        remixed.report.output_triangles,
        remixed.report.baked_maps_count,
        remixed.lods.len(),
        remixed.colliders.len(),
        remixed.moldpack_bytes.len(),
        remixed.report.vram_compression_ratio,
        remixed.glb_bytes.len()
    );
}

#[test]
fn remix_character_voxel_heat_rig_skinned_lods_and_glb_verification() {
    let char_base = build_character_base(&CharacterBaseOptions {
        archetype: CharacterArchetype::Heroic,
        resolution: 20,
        ..CharacterBaseOptions::default()
    })
    .expect("build character base");

    let opts = RemixOptions {
        asset_name: "remixed_hero".into(),
        repair_voxel_resolution: None,
        target_triangles: Some(400),
        quad_retopo: false,
        uv_mode: RemixUvMode::Smart,
        bake_maps: true,
        bake_resolution: 64,
        bake_ao_samples: 8,
        auto_rig_preset: Some(RigPreset::Biped),
        lod_ratios: vec![0.6],
        build_vhacd_colliders: false,
        texture_compression: RemixTextureCompression::Ktx2Bc1,
        ..RemixOptions::default()
    };

    let remixed = remix_mesh(&char_base.mesh, &opts).expect("remix character");
    validate(&remixed.mesh).expect("remixed character mesh valid");
    let skin = remixed.skin.as_ref().expect("expected voxel_heat skin");
    assert_eq!(skin.bones.len(), 13);
    assert_eq!(remixed.report.rig_bone_count, 13);
    assert_eq!(remixed.lods.len(), 1);
    assert!(remixed.lods[0].skin.is_some());

    // Verify skinned GLB passes strict skin + joint + weight validation.
    let glb_summary = verify_skinned_glb(&remixed.glb_bytes).expect("verify skinned glb");
    assert_eq!(glb_summary.joint_count, 13);
    assert!(glb_summary.vertex_count > 0);

    // Verify MOLDPAK1 roundtrip preserves the bound skin.
    let pack = MoldPack::from_bytes(&remixed.moldpack_bytes).expect("decode character moldpack");
    assert_eq!(pack.assets[0].skin.as_ref().unwrap().bones.len(), 13);
}

#[test]
fn remix_pipeline_is_bit_exact_deterministic_and_supports_quad_retopo() {
    let (_, sphere) = plan_and_evaluate(
        &PolyMesh::default(),
        &Operation::Primitive(Primitive::Sphere {
            radius: 1.0,
            segments: 16,
            rings: 10,
        }),
    )
    .expect("sphere primitive");

    let opts = RemixOptions {
        asset_name: "det_sphere".into(),
        repair_voxel_resolution: None,
        target_triangles: Some(200),
        quad_retopo: true,
        uv_mode: RemixUvMode::Smart,
        bake_maps: true,
        bake_resolution: 64,
        bake_ao_samples: 8,
        auto_rig_preset: None,
        lod_ratios: vec![0.5],
        build_vhacd_colliders: false,
        texture_compression: RemixTextureCompression::Ktx2Bc7,
        ..RemixOptions::default()
    };

    let run_a = remix_mesh(&sphere, &opts).expect("remix run A");
    let run_b = remix_mesh(&sphere, &opts).expect("remix run B");

    assert!(run_a.report.quad_retopo_applied);
    assert!(run_a.report.quad_ratio > 0.3);
    assert_eq!(run_a.report, run_b.report);
    assert_eq!(run_a.moldpack_bytes, run_b.moldpack_bytes);
    assert_eq!(run_a.glb_bytes, run_b.glb_bytes);
}
