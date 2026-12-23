use mesh_model::game::{FoliageParams, FoliageSpecies, generate_foliage};

fn verify_png_magic(bytes: &[u8]) {
    assert!(
        bytes.len() > 32 && bytes.starts_with(b"\x89PNG\r\n\x1a\n"),
        "expected valid PNG header ({} bytes)",
        bytes.len()
    );
}

#[test]
fn all_five_foliage_species_generate_valid_geometry_wind_weights_atlases_and_impostors() {
    let all_species = [
        FoliageSpecies::PineTree,
        FoliageSpecies::GnarledOak,
        FoliageSpecies::Deadwood,
        FoliageSpecies::Shrub,
        FoliageSpecies::GrassClump,
    ];

    for (idx, species) in all_species.into_iter().enumerate() {
        let params = FoliageParams::for_species(species, 100 + idx as u64);
        let asset = generate_foliage(&params).expect("generate foliage");

        // 1. Valid non-empty geometry for LOD0, LOD1, and cross-card impostor (all triangulate cleanly).
        assert!(
            !asset.mesh.vertices.is_empty() && !asset.mesh.faces.is_empty(),
            "{species:?} LOD0 empty"
        );
        mesh_model::triangulate(&asset.mesh).expect("LOD0 triangulates cleanly");
        mesh_model::triangulate(&asset.lod1_mesh).expect("LOD1 triangulates cleanly");
        mesh_model::triangulate(&asset.impostor_mesh).expect("impostor triangulates cleanly");
        assert!(
            !asset.lod1_mesh.vertices.is_empty() && !asset.lod1_mesh.faces.is_empty(),
            "{species:?} LOD1 empty"
        );
        assert!(
            asset.lod1_mesh.faces.len() < asset.mesh.faces.len(),
            "{species:?} LOD1 ({}) must reduce face count below LOD0 ({})",
            asset.lod1_mesh.faces.len(),
            asset.mesh.faces.len()
        );
        assert_eq!(
            asset.impostor_mesh.faces.len(),
            3,
            "{species:?} cross-card impostor must have 3 crossed planes"
        );
        assert_eq!(asset.impostor_mesh.vertices.len(), 12);

        // 2. Game attributes & vertex colors valid on every face corner.
        asset
            .mesh
            .game_attributes
            .validate(&asset.mesh)
            .expect("LOD0 attributes valid");
        asset
            .lod1_mesh
            .game_attributes
            .validate(&asset.lod1_mesh)
            .expect("LOD1 attributes valid");
        asset
            .impostor_mesh
            .game_attributes
            .validate(&asset.impostor_mesh)
            .expect("impostor attributes valid");

        assert_eq!(
            asset.mesh.game_attributes.colors.len(),
            asset.mesh.faces.len(),
            "{species:?} every LOD0 face must carry baked wind-weight vertex colors"
        );

        // 3. Wind-weight monotonicity: root R == 0.0, crown R > 0.7.
        assert_eq!(
            asset.stats.root_wind_min, 0.0,
            "{species:?} root vertices must have R == 0.0 trunk sway"
        );
        assert!(
            asset.stats.crown_wind_max > 0.7,
            "{species:?} crown vertices must have R > 0.7 trunk sway (got {})",
            asset.stats.crown_wind_max
        );

        // Verify impostor also pins root R == 0.0 and reaches R > 0.7 at crown.
        let mut imp_min_r = 1.0f32;
        let mut imp_max_r = 0.0f32;
        for cols in asset.impostor_mesh.game_attributes.colors.values() {
            for c in cols {
                imp_min_r = imp_min_r.min(c[0]);
                imp_max_r = imp_max_r.max(c[0]);
            }
        }
        assert_eq!(imp_min_r, 0.0);
        assert!(imp_max_r > 0.9);

        // 4. Procedural leaf atlas RGBA8 alpha coverage & tangent-space normal PNG validity.
        verify_png_magic(&asset.atlas.albedo_png);
        verify_png_magic(&asset.atlas.normal_png);
        verify_png_magic(&asset.impostor_albedo_png);
        assert!(
            (0.10..=0.88).contains(&asset.atlas.alpha_coverage),
            "{species:?} atlas alpha_coverage ({}) outside (0.10..=0.88)",
            asset.atlas.alpha_coverage
        );

        // Deadwood emits 0 leaf cards; leafy species emit > 0 leaf cards.
        if species == FoliageSpecies::Deadwood {
            assert_eq!(asset.stats.leaf_cards, 0);
        } else {
            assert!(
                asset.stats.leaf_cards > 0,
                "{species:?} expected > 0 leaf cards"
            );
        }
    }
}

#[test]
fn foliage_generation_is_bit_exact_deterministic_and_validates_inputs() {
    let params = FoliageParams::for_species(FoliageSpecies::GnarledOak, 4242);
    let a = generate_foliage(&params).expect("run A");
    let b = generate_foliage(&params).expect("run B");

    assert_eq!(a.mesh, b.mesh, "LOD0 must be bit-exact deterministic");
    assert_eq!(
        a.lod1_mesh, b.lod1_mesh,
        "LOD1 must be bit-exact deterministic"
    );
    assert_eq!(
        a.impostor_mesh, b.impostor_mesh,
        "impostor must be bit-exact deterministic"
    );
    assert_eq!(
        a.atlas, b.atlas,
        "leaf atlas must be bit-exact deterministic"
    );
    assert_eq!(a.impostor_albedo_png, b.impostor_albedo_png);
    assert_eq!(a.stats, b.stats);

    // Invalid parameters must be rejected cleanly.
    let mut bad = params.clone();
    bad.height = 0.0;
    assert!(generate_foliage(&bad).is_err());

    let mut bad_depth = params.clone();
    bad_depth.branch_depth = 9;
    assert!(generate_foliage(&bad_depth).is_err());

    let mut bad_res = params;
    bad_res.texture_resolution = 16;
    assert!(generate_foliage(&bad_res).is_err());
}
