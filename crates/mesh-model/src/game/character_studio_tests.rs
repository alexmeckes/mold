use super::character_garment::{
    BodyRegionPreset, GarmentKind, GarmentShellOptions as FittedGarmentOptions, fit_garment_shell,
};
use super::character_hardsurface::{
    CharacterPartOptions, CharacterPartSpec, WeaponPreset, build_character_part,
};
use super::character_pbr::{
    CharacterMaterialOptions, CharacterMaterialStyle, TrimEdgeMode,
    bake_cross_subtool_ao_and_curvature, bake_smart_material_maps,
    synthesize_character_pbr as synthesize_smart_character_pbr,
};
use super::character_sculpt_mesh::{
    SculptMeshOptions, SculptMeshSpec, SkullPartKind, build_sculpt_mesh,
};
use super::character_subd::{SubdCageOptions, SubdUvMode, build_subd_cage};

#[test]
fn subd_cage_builds_creased_solidified_mesh_deterministically() {
    let opts = SubdCageOptions {
        vertices: vec![
            [-0.2, -0.2, 0.0],
            [0.2, -0.2, 0.0],
            [0.2, 0.2, 0.0],
            [-0.2, 0.2, 0.0],
            [-0.16, -0.16, 0.25],
            [0.16, -0.16, 0.25],
            [0.16, 0.16, 0.25],
            [-0.16, 0.16, 0.25],
        ],
        quads: vec![
            [0, 1, 5, 4],
            [1, 2, 6, 5],
            [2, 3, 7, 6],
            [3, 0, 4, 7],
            [4, 5, 6, 7],
        ],
        creased_edges: vec![(4, 5, 0.9), (5, 6, 0.9), (6, 7, 0.9), (7, 4, 0.9)],
        mirror_x_weld: false,
        subdiv_levels: 2,
        solidify_thickness: 0.015,
        rim_bevel: 0.22,
        crease_deg: 34.0,
        uv_mode: SubdUvMode::BoxTriplanar,
        uv_scale: 1.0,
        material: 0,
    };
    let a = build_subd_cage(&opts).expect("subd cage must build");
    let b = build_subd_cage(&opts).expect("subd cage must be deterministic");
    assert_eq!(a.vertices.len(), b.vertices.len());
    assert_eq!(a.faces.len(), b.faces.len());
    assert!(a.faces.len() >= 100);
    assert!(a.edges.values().any(|e| e.crease > 0.5));
}

#[test]
fn cross_subtool_ao_curvature_and_smart_material_maps_bake_cleanly() {
    let mut blade = build_character_part(&CharacterPartOptions {
        spec: CharacterPartSpec::StylizedWeapon {
            preset: WeaponPreset::BroadswordBlade,
            origin: [0.0, 0.0, 0.0],
            rot_deg: [0.0, 0.0, 0.0],
            scale: 1.0,
            notched: true,
        },
        mirror_x: false,
        crease_deg: 24.0,
        subdiv_levels: 0,
        material: 0,
    })
    .expect("broadsword blade builds");
    let mut hilt = build_character_part(&CharacterPartOptions {
        spec: CharacterPartSpec::StylizedWeapon {
            preset: WeaponPreset::BroadswordHilt,
            origin: [0.0, 0.0, 0.0],
            rot_deg: [0.0, 0.0, 0.0],
            scale: 1.0,
            notched: false,
        },
        mirror_x: false,
        crease_deg: 24.0,
        subdiv_levels: 0,
        material: 0,
    })
    .expect("broadsword hilt builds");

    bake_cross_subtool_ao_and_curvature(&mut [&mut blade, &mut hilt], 8, 0.25, 1.0);
    assert_eq!(blade.game_attributes.colors.len(), blade.faces.len());
    assert_eq!(hilt.game_attributes.colors.len(), hilt.faces.len());

    let mat_opts = CharacterMaterialOptions {
        style: CharacterMaterialStyle::HeroPlate,
        base_color: [0.55, 0.60, 0.68],
        secondary_color: Some([0.22, 0.24, 0.28]),
        trim_color: Some([0.82, 0.68, 0.28]),
        trim_edges: TrimEdgeMode::Border,
        trim_width: 0.08,
        emissive_color: None,
        metallic: 0.85,
        roughness: 0.32,
        resolution: 64,
        seed: 7,
        rust_amount: 0.1,
        double_sided: false,
        hood_shadow: false,
        stubble: false,
        custom_albedo_path: None,
        uv_tile: [1.0, 1.0],
        uv_offset: [0.0, 0.0],
        color_tint: [1.0, 1.0, 1.0],
        relief_strength: 1.0,
    };
    let synth = synthesize_smart_character_pbr("hero_plate", &mat_opts)
        .expect("smart character PBR synthesis succeeds");
    let albedo_uri = synth
        .material
        .base_color_texture
        .as_ref()
        .expect("albedo texture present")
        .uri
        .as_str();
    let mr_uri = synth
        .material
        .metallic_roughness_texture
        .as_ref()
        .expect("mr texture present")
        .uri
        .as_str();
    let (shaded, mr_out, ao_out) = bake_smart_material_maps(
        &blade,
        &synth.embedded[albedo_uri],
        Some(&synth.embedded[mr_uri]),
        &mat_opts,
        64,
    )
    .expect("smart material map bake succeeds");
    assert!(shaded.starts_with(b"\x89PNG"));
    assert!(mr_out.starts_with(b"\x89PNG"));
    assert!(ao_out.starts_with(b"\x89PNG"));
}

#[test]
fn sculpt_mesh_and_fitted_garment_shell_build_cleanly() {
    let skull = build_sculpt_mesh(&SculptMeshOptions {
        spec: SculptMeshSpec::SculptedSkull {
            center: [0.0, 0.0, 1.65],
            scale: 1.0,
            part: SkullPartKind::default(),
        },
        mirror_x: false,
        crease_deg: 28.0,
        subdiv_levels: 0,
        material: 0,
    })
    .expect("sculpted skull builds");
    assert!(skull.faces.len() >= 40);

    let body =
        super::character_base::build_character_base(&super::character_base::CharacterBaseOptions {
            resolution: 16,
            ..Default::default()
        })
        .expect("character base builds");
    let cuirass = fit_garment_shell(
        &body.mesh,
        &FittedGarmentOptions {
            kind: GarmentKind::ExtractShell,
            region: BodyRegionPreset::Cuirass,
            z_frac: None,
            abs_x_range: None,
            side: None,
            offset: 0.018,
            thickness: 0.02,
            front_ridge: 0.01,
            bottom_flare: 0.0,
            top_flare: 0.0,
            pleats: 0,
            pleat_amp: 0.0,
            arc_deg: 85.0,
            material: 0,
            planar_front_uv: true,
        },
    )
    .expect("garment shell extracts cleanly");
    assert!(cuirass.faces.len() >= 20);
}
