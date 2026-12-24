#![forbid(unsafe_code)]

use mold::Operation;
use mold::prelude::*;

fn assert_valid_engine_mesh(mesh: &EngineMesh, material_count: usize) {
    assert!(!mesh.positions.is_empty(), "{}: empty positions", mesh.name);
    assert_eq!(mesh.positions.len(), mesh.normals.len());
    assert_eq!(mesh.positions.len(), mesh.uvs.len());
    assert_eq!(mesh.positions.len(), mesh.tangents.len());
    assert!(
        mesh.colors.is_empty() || mesh.colors.len() == mesh.positions.len(),
        "{}: colors len ({}) must be 0 or match positions len ({})",
        mesh.name,
        mesh.colors.len(),
        mesh.positions.len()
    );
    for c in &mesh.colors {
        assert!(c.iter().all(|v| v.is_finite()));
    }
    assert_eq!(mesh.indices.len(), mesh.triangle_count * 3);
    assert!(mesh.triangle_count > 0);

    let vertex_count = mesh.positions.len() as u32;
    for &idx in &mesh.indices {
        assert!(
            idx < vertex_count,
            "{}: index {idx} out of bounds ({vertex_count})",
            mesh.name
        );
    }

    for p in &mesh.positions {
        assert!(p.iter().all(|v| v.is_finite()));
    }
    for n in &mesh.normals {
        assert!(n.iter().all(|v| v.is_finite()));
        let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        assert!(
            (len - 1.0).abs() < 1e-3,
            "{}: non-unit normal {n:?} (len={len})",
            mesh.name
        );
    }
    for uv in &mesh.uvs {
        assert!(uv.iter().all(|v| v.is_finite()));
    }
    for t in &mesh.tangents {
        assert!(t.iter().all(|v| v.is_finite()));
        let len = (t[0] * t[0] + t[1] * t[1] + t[2] * t[2]).sqrt();
        assert!(
            (len - 1.0).abs() < 1e-3,
            "{}: non-unit tangent {t:?} (len={len})",
            mesh.name
        );
        assert!(
            t[3] == 1.0 || t[3] == -1.0,
            "{}: invalid tangent handedness {}",
            mesh.name,
            t[3]
        );
    }

    assert!(!mesh.submeshes.is_empty());
    let mut cursor = 0u32;
    for sm in &mesh.submeshes {
        assert!(sm.material_index < material_count);
        assert_eq!(sm.index_offset, cursor);
        assert!(sm.index_count > 0 && sm.index_count.is_multiple_of(3));
        cursor += sm.index_count;
    }
    assert_eq!(cursor as usize, mesh.indices.len());
}

#[test]
fn kiln_scifi_crate_full_pipeline_and_glb_verification() -> Result<()> {
    let top_recess = Model::box_solid([1.2, 0.8, 0.4])?.translate([0.0, 0.0, 1.25])?;

    let crate_model = Model::sketch_extrude(
        ProfileShape::RoundedRectangle {
            center: [0.0, 0.0],
            size: [2.0, 1.6],
            radius: 0.2,
            segments: 4,
        },
        vec![],
        1.2,
    )?
    .chamfer_outer_caps(0.1)?
    .boolean_diff(&top_recess)?
    .assign_material_all(
        "hull_armor",
        PbrMaterial::new("hull_armor", [0.22, 0.26, 0.30, 1.0])
            .metallic(0.85)
            .roughness(0.35),
    )?
    .assign_material_by_normal(
        "emissive_trim",
        [1.0, 0.0, 0.0],
        0.99,
        PbrMaterial::new("emissive_trim", [0.10, 0.85, 1.0, 1.0])
            .metallic(0.0)
            .roughness(0.20)
            .emissive([0.10, 0.70, 1.0]),
    )?
    .smart_uv_unwrap(SmartUvOptions::default())?
    .generate_lods(&[0.5, 0.25], LodMethod::Qem)?
    .fit_collision(AutoCollisionMode::ConvexHull, 1, 32, "kiln_crate")?;

    assert_eq!(crate_model.self_intersections()?, 0);
    assert!(crate_model.signed_volume()? > 0.0);

    let uv = crate_model
        .uv_report()
        .expect("smart_uv_unwrap should record a UV report");
    assert_eq!(uv.overlap_count, 0, "{uv:?}");
    assert_eq!(uv.out_of_tile_count, 0, "{uv:?}");
    assert!(uv.utilization > 0.25, "low UV utilization: {uv:?}");
    assert_eq!(crate_model.collider_containment(), Some(1.0));

    let asset = crate_model.to_engine_asset("kiln_crate")?;
    assert_eq!(asset.name, "kiln_crate");
    assert_eq!(asset.materials.len(), 2);
    assert_eq!(asset.materials[0].name.as_deref(), Some("hull_armor"));
    assert_eq!(asset.materials[1].name.as_deref(), Some("emissive_trim"));
    assert_eq!(asset.materials[1].emissive_factor, [0.10, 0.70, 1.0]);

    assert_eq!(asset.lods.len(), 2);
    assert_eq!(asset.lod0.lod_level, 0);
    assert_eq!(asset.lods[0].lod_level, 1);
    assert_eq!(asset.lods[1].lod_level, 2);
    assert!(
        asset.lod0.triangle_count > asset.lods[0].triangle_count
            && asset.lods[0].triangle_count > asset.lods[1].triangle_count,
        "expected strictly decreasing LOD triangles: LOD0={}, LOD1={}, LOD2={}",
        asset.lod0.triangle_count,
        asset.lods[0].triangle_count,
        asset.lods[1].triangle_count
    );

    assert_valid_engine_mesh(&asset.lod0, asset.materials.len());
    assert_eq!(asset.lod0.submeshes.len(), 2);
    for lod in &asset.lods {
        assert_valid_engine_mesh(lod, asset.materials.len());
    }

    assert_eq!(asset.colliders.len(), 1);
    let collider = &asset.colliders[0];
    assert!(collider.name.starts_with("UCX_kiln_crate_"));
    assert_eq!(collider.kind, "convex_hull");
    assert_eq!(asset.collider_containment, Some(1.0));
    assert!(!collider.positions.is_empty());
    assert_eq!(collider.positions.len(), collider.normals.len());
    assert!(!collider.indices.is_empty() && collider.indices.len().is_multiple_of(3));
    let col_verts = collider.positions.len() as u32;
    assert!(collider.indices.iter().all(|&i| i < col_verts));

    let glb_bytes = asset.to_glb_bytes()?;
    assert_eq!(&glb_bytes[0..4], b"glTF");
    let check = mesh_model::export_checks::check_glb_bytes(&glb_bytes)
        .expect("GLB check must parse generated bundle");
    assert_eq!(check["ok"], serde_json::json!(true), "{check}");
    assert_eq!(crate_model.to_glb_bytes("kiln_crate")?, glb_bytes);

    let obj = asset.to_obj_string()?;
    assert!(obj.contains("v "));
    assert!(obj.contains("vt "));
    assert!(obj.contains("vn "));
    assert!(obj.contains("usemtl hull_armor"));
    assert!(obj.contains("usemtl emissive_trim"));

    Ok(())
}

#[test]
fn nema23_five_hole_flange_euler_bounds_and_binary_checkpoint_roundtrip() -> Result<()> {
    let holes = vec![
        NamedHole {
            name: "center_bore".into(),
            shape: ProfileShape::Circle {
                center: [0.0, 0.0],
                radius: 11.0,
                segments: 16,
            },
        },
        NamedHole {
            name: "mount_ne".into(),
            shape: ProfileShape::Circle {
                center: [23.5, 23.5],
                radius: 2.6,
                segments: 12,
            },
        },
        NamedHole {
            name: "mount_nw".into(),
            shape: ProfileShape::Circle {
                center: [-23.5, 23.5],
                radius: 2.6,
                segments: 12,
            },
        },
        NamedHole {
            name: "mount_sw".into(),
            shape: ProfileShape::Circle {
                center: [-23.5, -23.5],
                radius: 2.6,
                segments: 12,
            },
        },
        NamedHole {
            name: "mount_se".into(),
            shape: ProfileShape::Circle {
                center: [23.5, -23.5],
                radius: 2.6,
                segments: 12,
            },
        },
    ];

    let pilot_recess = Model::cylinder(19.05, 4.0, 16)?.translate([0.0, 0.0, 8.0])?;

    let flange = Model::sketch_extrude(
        ProfileShape::RoundedRectangle {
            center: [0.0, 0.0],
            size: [57.0, 57.0],
            radius: 5.0,
            segments: 4,
        },
        holes,
        8.0,
    )?
    .chamfer_outer_caps(1.0)?
    .boolean_diff(&pilot_recess)?;

    assert_eq!(flange.euler_characteristic(), -8);
    assert_eq!(flange.self_intersections()?, 0);
    assert!(flange.signed_volume()? > 0.0);

    let (lo, hi) = flange.bounds().expect("flange must have bounds");
    let expected_lo = [-28.5_f32, -28.5, 0.0];
    let expected_hi = [28.5_f32, 28.5, 8.0];
    for axis in 0..3 {
        assert!(
            (lo[axis] - expected_lo[axis]).abs() < 1e-3,
            "min[{axis}] = {}, expected {}",
            lo[axis],
            expected_lo[axis]
        );
        assert!(
            (hi[axis] - expected_hi[axis]).abs() < 1e-3,
            "max[{axis}] = {}, expected {}",
            hi[axis],
            expected_hi[axis]
        );
    }

    let checkpoint = flange.to_binary_checkpoint()?;
    assert_eq!(&checkpoint[0..8], b"GEOMBIN1");
    assert_eq!(u32::from_le_bytes(checkpoint[8..12].try_into().unwrap()), 3);

    let restored = Model::from_binary(&checkpoint)?;
    assert_eq!(restored.revision(), flange.revision());
    assert_eq!(restored.euler_characteristic(), -8);
    assert_eq!(restored.bounds(), flange.bounds());
    assert_eq!(restored.triangle_count()?, flange.triangle_count()?);
    assert_eq!(restored.mesh(), flange.mesh());
    assert_eq!(restored.self_intersections()?, 0);

    Ok(())
}

#[test]
fn undo_redo_and_atomic_rollback_on_invalid_operation() -> Result<()> {
    let mut model = Model::box_solid([2.0, 2.0, 2.0])?;
    assert!((model.signed_volume()? - 8.0).abs() < 1e-6);

    model = model.scale([2.0, 1.0, 1.0])?;
    assert!((model.signed_volume()? - 16.0).abs() < 1e-6);

    assert!(model.undo()?);
    assert!((model.signed_volume()? - 8.0).abs() < 1e-6);

    assert!(model.redo()?);
    assert!((model.signed_volume()? - 16.0).abs() < 1e-6);
    assert!(!model.redo()?);

    let rev_before = model.revision();
    let mesh_before = model.mesh().clone();

    // Missing face ID must fail atomically without modifying revision or mesh.
    let missing_err = model.apply_operation(Operation::Inset {
        face: FaceId(999_999),
        distance: 0.1,
    });
    assert!(missing_err.is_err());
    assert_eq!(model.revision(), rev_before);
    assert_eq!(model.mesh(), &mesh_before);

    // Oversized geometric inset must fail atomically without modifying revision or mesh.
    let top_face = model.select_faces_by_normal([0.0, 0.0, 1.0], 0.99)?[0];
    let geom_err = model.apply_operation(Operation::Inset {
        face: top_face,
        distance: 100.0,
    });
    assert!(geom_err.is_err());
    assert_eq!(model.revision(), rev_before);
    assert_eq!(model.mesh(), &mesh_before);

    // Undo history remains completely intact after rejected operations.
    assert!(model.undo()?);
    assert!((model.signed_volume()? - 8.0).abs() < 1e-6);

    Ok(())
}

#[test]
fn primitives_transforms_deforms_revolve_and_plane_cut() -> Result<()> {
    let sphere = Model::sphere(1.0, 12, 8)?;
    assert!(sphere.signed_volume()? > 3.5);
    assert_eq!(sphere.self_intersections()?, 0);

    let capsule = Model::capsule(0.5, 1.5, 12, 4)?;
    assert!(capsule.signed_volume()? > 1.0);

    let torus = Model::torus(2.0, 0.5, 16, 8)?;
    assert_eq!(torus.euler_characteristic(), 0);

    let vase = Model::revolve(
        &[[0.0, 0.0], [1.0, 0.0], [0.8, 1.5], [1.1, 2.5], [0.0, 2.5]],
        16,
        360.0,
    )?;
    assert!(vase.signed_volume()? > 0.0);
    assert_eq!(vase.self_intersections()?, 0);

    let cut = vase.plane_cut([0.0, 0.0, 1.25], [0.0, 0.0, 1.0], CutSide::Negative)?;
    let (_, hi) = cut.bounds().expect("cut bounds");
    assert!((hi[2] - 1.25).abs() < 1e-3);

    let deformed = Model::box_solid([1.0, 1.0, 3.0])?
        .subdivide(1)?
        .taper_z(0.6)?
        .twist_z(45.0)?
        .bend_z(20.0)?
        .rotate_xyz_deg([0.0, 0.0, 90.0])?;
    assert!(deformed.signed_volume()? > 0.0);
    assert_eq!(deformed.self_intersections()?, 0);

    Ok(())
}

#[test]
fn auto_smooth_and_baked_pbr_maps_embed_in_glb_bundle() -> Result<()> {
    const PNG_MAGIC: &[u8; 8] = b"\x89PNG\r\n\x1a\n";

    let top_recess = Model::box_solid([1.2, 0.8, 0.4])?.translate([0.0, 0.0, 1.25])?;

    let crate_model = Model::sketch_extrude(
        ProfileShape::RoundedRectangle {
            center: [0.0, 0.0],
            size: [2.0, 1.6],
            radius: 0.2,
            segments: 4,
        },
        vec![],
        1.2,
    )?
    .chamfer_outer_caps(0.1)?
    .boolean_diff(&top_recess)?
    .auto_smooth(35.0)?
    .assign_material_all(
        "hull_armor",
        PbrMaterial::new("hull_armor", [0.22, 0.26, 0.30, 1.0])
            .metallic(0.85)
            .roughness(0.35)
            .occlusion_strength(0.9),
    )?
    .smart_uv_unwrap(SmartUvOptions::default())?
    .bake_pbr_maps(BakeOptions {
        resolution: 128,
        ao_samples: 8,
        ..Default::default()
    })?
    .generate_lods(&[0.5, 0.25], LodMethod::Qem)?
    .fit_collision(AutoCollisionMode::ConvexHull, 1, 32, "baked_crate")?;

    assert_eq!(crate_model.self_intersections()?, 0);
    assert!(
        crate_model
            .mesh()
            .faces
            .values()
            .any(|f| f.shading == mesh_model::FaceShading::Smooth),
        "auto_smooth must mark smooth faces"
    );
    assert!(
        crate_model.mesh().edges.values().any(|e| e.crease >= 1.0),
        "auto_smooth must crease sharp edges above the angle threshold"
    );

    let baked = crate_model
        .baked_maps()
        .expect("bake_pbr_maps should store baked maps on Model");
    assert_eq!(baked.resolution, 128);
    assert!(baked.rasterized_texels > 0);
    assert!(baked.coverage > 0.0 && baked.coverage <= 1.0);
    assert!(baked.mean_ao > 0.0 && baked.mean_ao <= 1.0);

    let ao_png = baked.ao_png.as_ref().expect("baked AO PNG must be present");
    let normal_png = baked
        .normal_png
        .as_ref()
        .expect("baked normal PNG must be present");
    assert!(ao_png.starts_with(PNG_MAGIC), "AO output must be valid PNG");
    assert!(
        normal_png.starts_with(PNG_MAGIC),
        "normal output must be valid PNG"
    );
    if let Some(ref curvature_png) = baked.curvature_png {
        assert!(
            curvature_png.starts_with(PNG_MAGIC),
            "curvature output must be valid PNG"
        );
    }

    let asset = crate_model.to_engine_asset("baked_crate")?;
    assert!(asset.baked_maps.is_some());
    assert!(asset.embedded_textures.contains_key("baked_ao.png"));
    assert!(asset.embedded_textures.contains_key("baked_normal.png"));
    assert_valid_engine_mesh(&asset.lod0, asset.materials.len());
    for lod in &asset.lods {
        assert_valid_engine_mesh(lod, asset.materials.len());
    }

    let glb_bytes = asset.to_glb_bytes()?;
    assert_eq!(&glb_bytes[0..4], b"glTF");
    let check = mesh_model::export_checks::check_glb_bytes(&glb_bytes)
        .expect("check_glb_bytes must succeed on baked GLB bundle");
    assert_eq!(check["ok"], serde_json::json!(true), "{check}");
    assert_eq!(crate_model.to_glb_bytes("baked_crate")?, glb_bytes);

    let json_len = u32::from_le_bytes(glb_bytes[12..16].try_into().unwrap()) as usize;
    let doc: serde_json::Value =
        serde_json::from_slice(&glb_bytes[20..20 + json_len]).expect("GLB JSON chunk must parse");
    let images = doc["images"]
        .as_array()
        .expect("GLB must embed baked images");
    let textures = doc["textures"]
        .as_array()
        .expect("GLB must define baked textures");
    assert_eq!(images.len(), 2, "expected AO + normal images: {doc}");
    assert_eq!(textures.len(), 2, "expected AO + normal textures: {doc}");

    let mat0 = &doc["materials"][0];
    assert!(
        mat0.get("occlusionTexture").is_some(),
        "materials[0] missing occlusionTexture: {mat0}"
    );
    assert!(
        mat0.get("normalTexture").is_some(),
        "materials[0] missing normalTexture: {mat0}"
    );
    assert!(mat0["occlusionTexture"]["index"].is_number());
    assert!(mat0["normalTexture"]["index"].is_number());

    Ok(())
}

#[test]
fn world_building_architecture_foliage_and_terrain() -> Result<()> {
    let wall = Model::wall_path(WallPathParams {
        nodes: vec![[0.0, 0.0], [8.0, 0.0]],
        segments: vec![[0, 1]],
        thickness: 0.5,
        base_elevation: 0.0,
        top_elevation: 3.0,
        openings: vec![
            WallOpening {
                segment: 0,
                position: WallOpeningPosition::Distance { value: 2.0 },
                width: 1.0,
                sill: 0.0,
                height: 2.0,
            },
            WallOpening {
                segment: 0,
                position: WallOpeningPosition::Fraction { value: 0.75 },
                width: 2.0,
                sill: 1.0,
                height: 1.0,
            },
        ],
        material: 0,
    })?;

    let stairs = Model::stairs(StairsParams {
        origin: [0.0, 0.0],
        direction: [1.0, 0.0],
        start_elevation: 0.0,
        end_elevation: 2.0,
        width: 1.5,
        riser_count: 10,
        tread_depth: 0.3,
        bottom_elevation: -0.25,
        start_landing: 0.8,
        end_landing: 0.8,
        material: 0,
    })?;

    let roof = Model::building_roof(BuildingRoofParams {
        footprint: RoofFootprint::Rectangle {
            min: [0.0, 0.0],
            size: [8.0, 6.0],
        },
        style: RoofStyle::Gable,
        eave_height: 3.0,
        pitch: 0.5,
        thickness: 0.25,
        overhang: 0.4,
        material: 0,
    })?;

    let make_arm = |a: [f64; 2], b: [f64; 2], c: [f64; 2]| BranchNetworkArm {
        stations: vec![
            BranchNetworkStation {
                center: a,
                radius: 0.25,
            },
            BranchNetworkStation {
                center: b,
                radius: 0.2,
            },
            BranchNetworkStation {
                center: c,
                radius: 0.1,
            },
        ],
    };
    let branch = Model::branch_network(BranchNetworkParams {
        junction: [0.0, 0.0, 3.0],
        junction_radius: 0.25,
        collar_segments: 3,
        radial_segments: 8,
        arms: [
            make_arm([0.0, 2.0], [0.0, 1.0], [0.15, 0.25]),
            make_arm([1.0, 4.0], [2.0, 5.0], [2.7, 6.2]),
            make_arm([-1.0, 4.0], [-2.0, 5.0], [-2.7, 6.0]),
        ],
        material: 0,
    })?;

    let rosette = Model::plant_rosette(PlantRosetteParams {
        origin: [0.0; 3],
        base_radius: 0.08,
        segments: 6,
        blades: (0..3)
            .map(|i| RosetteBlade {
                angle: std::f64::consts::TAU * i as f64 / 3.0,
                spread: 0.15,
                lean: 0.35,
                height: 0.7,
                curl: 0.05,
                width: 0.12,
                camber: 0.015,
                twist: 0.1,
            })
            .collect(),
        material: 0,
    })?;

    let flare = Model::root_flare(RootFlareParams {
        origin: [0.0, 0.0, 0.0],
        height: 1.5,
        trunk_radius: 0.35,
        base_radius: 0.5,
        rotation: 0.0,
        radial_segments: 16,
        height_segments: 4,
        lobes: (0..4)
            .map(|i| RootFlareLobe {
                angle: std::f64::consts::FRAC_PI_2 * i as f64,
                reach: 0.35,
                angular_width: 0.6,
            })
            .collect(),
        cap_top: true,
        material: 0,
    })?;

    let terrain = Model::heightfield([8.0, 8.0], [2, 2], vec![0.0; 9], Some(-1.0))?
        .terrain_grade(TerrainGradeParams {
            footprint: vec![[-0.5, -0.5], [0.5, -0.5], [0.5, 0.5], [-0.5, 0.5]],
            transition: vec![[-1.5, -1.5], [1.5, -1.5], [1.5, 1.5], [-1.5, 1.5]],
            plane: [0.25, 0.0, 0.0],
            max_displacement: 1.0,
        })?
        .terrain_strip(TerrainStripParams {
            path: vec![[-2.5, 0.0], [2.5, 0.0]],
            width: 0.8,
            thickness: Some(0.15),
            vertical_offset: 0.3,
            miter_limit: 4.0,
        })?;

    for (label, model) in [
        ("wall_path", &wall),
        ("stairs", &stairs),
        ("building_roof", &roof),
        ("branch_network", &branch),
        ("plant_rosette", &rosette),
        ("root_flare", &flare),
        ("terrain_graded_strip", &terrain),
    ] {
        assert!(
            model.triangle_count()? > 0,
            "{label} must produce non-empty triangles"
        );
        assert!(model.bounds().is_some(), "{label} must have finite bounds");
        assert_eq!(
            model.self_intersections()?,
            0,
            "{label} must have zero self-intersections"
        );

        let obj = model.to_obj_string()?;
        assert!(obj.contains("v "), "{label}: OBJ missing vertices");
        assert!(obj.contains("f "), "{label}: OBJ missing faces");

        let glb = model.to_glb_bytes(label)?;
        assert_eq!(&glb[0..4], b"glTF", "{label}: invalid GLB header");
        let check = mesh_model::export_checks::check_glb_bytes(&glb)
            .expect("GLB check must parse generated world-building bundle");
        assert_eq!(check["ok"], serde_json::json!(true), "{label}: {check}");
    }

    Ok(())
}

#[test]
fn sculpted_boulder_and_high_to_low_normal_bake_pipeline() -> Result<()> {
    const PNG_MAGIC: &[u8; 8] = b"\x89PNG\r\n\x1a\n";

    let low_poly_base = Model::box_solid([1.0, 1.0, 1.0])?.subdivide(2)?;

    let high_poly = Model::box_solid([1.0, 1.0, 1.0])?
        .subdivide(3)?
        .sculpt_noise(
            SculptNoiseKind::RockFacet,
            0.08,
            2.5,
            4,
            42,
            Some(SculptSymmetry::X),
        )?
        .sculpt_stroke(
            SculptBrushKind::Crease,
            &[[0.25, -0.2, 0.55], [0.25, 0.2, 0.55]],
            0.3,
            0.35,
            None,
            SculptFalloff::Smooth,
            Some(SculptSymmetry::X),
        )?
        .auto_smooth(45.0)?;

    assert_eq!(high_poly.self_intersections()?, 0);
    assert!(high_poly.signed_volume()? > 0.0);

    let low_poly = low_poly_base
        .auto_smooth(45.0)?
        .assign_material_all(
            "boulder_rock",
            PbrMaterial::new("boulder_rock", [0.42, 0.40, 0.38, 1.0])
                .metallic(0.0)
                .roughness(0.85)
                .occlusion_strength(0.9),
        )?
        .smart_uv_unwrap(SmartUvOptions::default())?
        .bake_from_high_poly(
            &high_poly,
            HighToLowBakeOptions {
                bake: BakeOptions {
                    resolution: 128,
                    ao_samples: 8,
                    ..Default::default()
                },
                ..Default::default()
            },
        )?
        .fit_collision(AutoCollisionMode::ConvexHull, 1, 32, "boulder")?;

    assert_eq!(low_poly.self_intersections()?, 0);

    let baked = low_poly
        .baked_maps()
        .expect("bake_from_high_poly should store baked maps on Model");
    assert_eq!(baked.resolution, 128);
    assert!(baked.rasterized_texels > 0);
    assert!(baked.coverage > 0.0 && baked.coverage <= 1.0);
    assert!(baked.mean_ao > 0.0 && baked.mean_ao <= 1.0);

    let ao_png = baked.ao_png.as_ref().expect("baked AO PNG must be present");
    let normal_png = baked
        .normal_png
        .as_ref()
        .expect("baked normal PNG must be present");
    assert!(ao_png.starts_with(PNG_MAGIC), "AO output must be valid PNG");
    assert!(
        normal_png.starts_with(PNG_MAGIC),
        "normal output must be valid PNG"
    );

    let asset = low_poly.to_engine_asset("boulder")?;
    assert!(asset.baked_maps.is_some());
    assert!(asset.embedded_textures.contains_key("baked_ao.png"));
    assert!(asset.embedded_textures.contains_key("baked_normal.png"));
    assert_valid_engine_mesh(&asset.lod0, asset.materials.len());

    let glb_bytes = low_poly.to_glb_bytes("boulder")?;
    assert_eq!(&glb_bytes[0..4], b"glTF");
    let check = mesh_model::export_checks::check_glb_bytes(&glb_bytes)
        .expect("check_glb_bytes must succeed on high-to-low baked GLB bundle");
    assert_eq!(check["ok"], serde_json::json!(true), "{check}");

    let json_len = u32::from_le_bytes(glb_bytes[12..16].try_into().unwrap()) as usize;
    let doc: serde_json::Value =
        serde_json::from_slice(&glb_bytes[20..20 + json_len]).expect("GLB JSON chunk must parse");
    let images = doc["images"]
        .as_array()
        .expect("GLB must embed baked images");
    let textures = doc["textures"]
        .as_array()
        .expect("GLB must define baked textures");
    assert_eq!(images.len(), 2, "expected AO + normal images: {doc}");
    assert_eq!(textures.len(), 2, "expected AO + normal textures: {doc}");

    let mat0 = &doc["materials"][0];
    assert!(
        mat0.get("occlusionTexture").is_some(),
        "materials[0] missing occlusionTexture: {mat0}"
    );
    assert!(
        mat0.get("normalTexture").is_some(),
        "materials[0] missing normalTexture: {mat0}"
    );

    Ok(())
}

#[test]
fn reshape_arap_elastically_deforms_mesh() -> Result<()> {
    let base = Model::box_solid([1.0, 1.0, 1.0])?.subdivide(2)?;

    let pin_vertices: Vec<VertexId> = base
        .mesh()
        .vertices
        .iter()
        .filter_map(|(&vid, p)| (p[2] <= -0.35).then_some(vid))
        .collect();
    let handle_vertices: Vec<VertexId> = base
        .mesh()
        .vertices
        .iter()
        .filter_map(|(&vid, p)| (p[2] >= 0.35).then_some(vid))
        .collect();
    assert!(!pin_vertices.is_empty());
    assert!(!handle_vertices.is_empty());

    let pin_positions_before: Vec<(VertexId, [f32; 3])> = pin_vertices
        .iter()
        .map(|&vid| (vid, base.mesh().vertices[&vid]))
        .collect();
    let top_x_before: f64 = handle_vertices
        .iter()
        .map(|vid| f64::from(base.mesh().vertices[vid][0]))
        .sum::<f64>()
        / handle_vertices.len() as f64;

    let deformed = base.reshape_arap(
        &pin_vertices,
        &handle_vertices,
        [0.15, 0.0, 0.0],
        [0.0, 12.0, 0.0],
        false,
    )?;

    assert_eq!(deformed.self_intersections()?, 0);
    assert!(deformed.signed_volume()? > 0.0);

    let top_x_after: f64 = handle_vertices
        .iter()
        .map(|vid| f64::from(deformed.mesh().vertices[vid][0]))
        .sum::<f64>()
        / handle_vertices.len() as f64;
    let delta_x = top_x_after - top_x_before;
    assert!(
        (delta_x - 0.15).abs() < 1e-3,
        "expected top centroid to shift by +0.15 along X, got delta_x={delta_x} (before={top_x_before}, after={top_x_after})"
    );

    for (vid, before) in pin_positions_before {
        let after = deformed.mesh().vertices[&vid];
        let drift = ((after[0] - before[0]).powi(2)
            + (after[1] - before[1]).powi(2)
            + (after[2] - before[2]).powi(2))
        .sqrt();
        assert!(
            drift < 1e-5,
            "pinned vertex {} drifted by {drift} ({before:?} -> {after:?})",
            vid.0
        );
    }

    Ok(())
}

#[test]
fn stl_3mf_export_and_fast_subdivide_4() -> Result<()> {
    let subd = Model::box_solid([2.0, 2.0, 2.0])?.subdivide(4)?;

    assert_eq!(subd.mesh().faces.len(), 1_536);
    assert_eq!(subd.self_intersections()?, 0);
    assert!(subd.signed_volume()? > 0.0);

    let stl_bytes = subd.to_stl_bytes("subd_cube")?;
    let stl_summary: StlSummary = mesh_model::stl::verify_binary_stl(&stl_bytes)?;
    assert_eq!(stl_summary.triangle_count, 3_072);

    let ascii_stl = subd.to_ascii_stl("subd_cube")?;
    assert!(ascii_stl.starts_with("solid subd_cube"));
    assert!(ascii_stl.trim_end().ends_with("endsolid subd_cube"));
    assert_eq!(ascii_stl.matches("facet normal ").count(), 3_072);

    let threemf_bytes = subd.to_3mf_bytes("subd_cube", ThreeMfUnit::Millimeter)?;
    let threemf_summary: ThreeMfSummary = mesh_model::threemf::verify_3mf(&threemf_bytes)?;
    assert_eq!(threemf_summary.triangle_count, 3_072);
    assert_eq!(threemf_summary.object_count, 1);
    assert_eq!(threemf_summary.unit, "millimeter");

    Ok(())
}

#[test]
fn multi_part_assembly_clearance_glb_and_3mf() -> Result<()> {
    let base_flange = Model::sketch_extrude(
        ProfileShape::RoundedRectangle {
            center: [0.0, 0.0],
            size: [4.0, 4.0],
            radius: 0.4,
            segments: 3,
        },
        vec![NamedHole {
            name: "center_bore".into(),
            shape: ProfileShape::Circle {
                center: [0.0, 0.0],
                radius: 0.8,
                segments: 12,
            },
        }],
        0.6,
    )?
    .assign_material_all(
        "flange_steel",
        PbrMaterial::new("flange_steel", [0.55, 0.58, 0.62, 1.0])
            .metallic(0.85)
            .roughness(0.35),
    )?;

    let mating_lid = Model::sketch_extrude(
        ProfileShape::RoundedRectangle {
            center: [0.0, 0.0],
            size: [4.0, 4.0],
            radius: 0.4,
            segments: 3,
        },
        vec![],
        0.4,
    )?;

    let bolt = Model::cylinder(0.25, 0.8, 12)?;

    let mut assembly = Assembly::new();
    assembly
        .add_part("base_flange", &base_flange)?
        .add_part("mating_lid", &mating_lid)?
        .add_part("bolt", &bolt)?
        .place("base", "base_flange", [0.0, 0.0, 0.0], [0.0, 0.0, 0.0])?
        .place_above("lid", "mating_lid", "base", 0.2)?
        .place_above("fastener", "bolt", "lid", 0.2)?;

    let clear_report: ClearanceReport = assembly.check_clearances(0.05)?;
    assert!(
        clear_report.all_clear,
        "expected cleared stacked assembly: {clear_report:?}"
    );
    assert_eq!(clear_report.pairs.len(), 3);
    for pair in &clear_report.pairs {
        assert_eq!(pair.classification, ClearanceClassification::Separated);
        assert_eq!(pair.clearance_pass, Some(true));
        assert!(pair.minimum_surface_distance >= 0.19);
    }

    let glb_bytes = assembly.to_glb_bytes()?;
    assert_eq!(&glb_bytes[0..4], b"glTF");
    let glb_check = mesh_model::export_checks::check_glb_bytes(&glb_bytes)
        .expect("assembly GLB check must parse generated bundle");
    assert_eq!(glb_check["ok"], serde_json::json!(true), "{glb_check}");

    let threemf_bytes = assembly.to_3mf_bytes(ThreeMfUnit::Millimeter)?;
    let threemf_summary = mesh_model::threemf::verify_3mf(&threemf_bytes)?;
    assert_eq!(threemf_summary.object_count, 3);
    assert_eq!(threemf_summary.unit, "millimeter");
    assert!(threemf_summary.triangle_count > 0);

    // Add an intentionally overlapping instance intersecting the solid lid at Z in [0.8, 1.2].
    assembly.place("clash_bolt", "bolt", [0.0, 0.0, 1.0], [0.0, 0.0, 0.0])?;
    let clash_report = assembly.check_clearances(0.0)?;
    assert!(
        !clash_report.all_clear,
        "expected overlapping instance to fail clearance check: {clash_report:?}"
    );
    assert!(
        clash_report
            .pairs
            .iter()
            .any(|p| p.clearance_pass == Some(false))
    );

    Ok(())
}

#[test]
fn import_obj_stl_glb_roundtrip_and_materials() -> Result<()> {
    let source = Model::box_solid([2.0, 1.6, 1.2])?
        .chamfer_outer_caps(0.15)?
        .assign_material_all(
            "steel",
            PbrMaterial::new("steel", [0.65, 0.68, 0.72, 1.0])
                .metallic(0.85)
                .roughness(0.30),
        )?
        .assign_material_by_normal(
            "trim",
            [0.0, 0.0, 1.0],
            0.99,
            PbrMaterial::new("trim", [0.95, 0.55, 0.12, 1.0])
                .metallic(0.20)
                .roughness(0.25),
        )?
        .smart_uv_unwrap(SmartUvOptions::default())?;

    let (expected_lo, expected_hi) = source.bounds().expect("source model must have bounds");

    let obj_text = source.to_obj_string()?;
    let stl_bytes = source.to_stl_bytes("beveled_box")?;
    let glb_bytes = source.to_glb_bytes("beveled_box")?;

    let obj_model = Model::from_obj_str(&obj_text, ImportOptions::default())?;
    let stl_model = Model::from_stl_bytes(&stl_bytes, ImportOptions::default())?;
    let glb_model = Model::from_glb_bytes(&glb_bytes, ImportOptions::default())?;

    for (label, imported) in [
        ("obj", &obj_model),
        ("stl", &stl_model),
        ("glb", &glb_model),
    ] {
        assert!(
            !imported.mesh().faces.is_empty(),
            "{label}: expected non-empty faces"
        );
        assert_eq!(
            imported.self_intersections()?,
            0,
            "{label}: expected zero self-intersections"
        );
        let (lo, hi) = imported
            .bounds()
            .unwrap_or_else(|| panic!("{label}: expected finite bounds"));
        for axis in 0..3 {
            assert!(
                (lo[axis] - expected_lo[axis]).abs() < 1e-3,
                "{label}: min[{axis}] = {}, expected {}",
                lo[axis],
                expected_lo[axis]
            );
            assert!(
                (hi[axis] - expected_hi[axis]).abs() < 1e-3,
                "{label}: max[{axis}] = {}, expected {}",
                hi[axis],
                expected_hi[axis]
            );
        }
    }

    let glb_asset = glb_model.to_engine_asset("beveled_box_roundtrip")?;
    assert_valid_engine_mesh(&glb_asset.lod0, glb_asset.materials.len());
    let material_names: std::collections::BTreeSet<&str> = glb_asset
        .materials
        .iter()
        .filter_map(|m| m.name.as_deref())
        .collect();
    assert!(
        material_names.contains("steel"),
        "expected GLB roundtrip to preserve 'steel', got {material_names:?}"
    );
    assert!(
        material_names.contains("trim"),
        "expected GLB roundtrip to preserve 'trim', got {material_names:?}"
    );

    // Imported STL meshes are first-class editable solids.
    let stl_faces_before = stl_model.mesh().faces.len();
    let edited_stl = stl_model.subdivide(1)?;
    assert!(edited_stl.mesh().faces.len() > stl_faces_before);
    assert_eq!(edited_stl.self_intersections()?, 0);
    assert!(edited_stl.signed_volume()? > 0.0);

    Ok(())
}

#[test]
fn repair_mesh_welds_fixes_winding_and_fills_missing_face() -> Result<()> {
    use std::fmt::Write as _;

    // 2x2x2 cube spanning [-1, 1]^3 with the top (+Z) face omitted (10 triangles total)
    // and the final left-face triangle intentionally inverted.
    let b0 = [-1.0_f32, -1.0, -1.0];
    let b1 = [1.0, -1.0, -1.0];
    let b2 = [1.0, 1.0, -1.0];
    let b3 = [-1.0, 1.0, -1.0];
    let t0 = [-1.0, -1.0, 1.0];
    let t1 = [1.0, -1.0, 1.0];
    let t2 = [1.0, 1.0, 1.0];
    let t3 = [-1.0, 1.0, 1.0];

    let facets: [([f32; 3], [[f32; 3]; 3]); 10] = [
        // Bottom (-Z)
        ([0.0, 0.0, -1.0], [b0, b3, b2]),
        ([0.0, 0.0, -1.0], [b0, b2, b1]),
        // Front (-Y)
        ([0.0, -1.0, 0.0], [b0, b1, t1]),
        ([0.0, -1.0, 0.0], [b0, t1, t0]),
        // Right (+X)
        ([1.0, 0.0, 0.0], [b1, b2, t2]),
        ([1.0, 0.0, 0.0], [b1, t2, t1]),
        // Back (+Y)
        ([0.0, 1.0, 0.0], [b2, b3, t3]),
        ([0.0, 1.0, 0.0], [b2, t3, t2]),
        // Left (-X): second triangle intentionally inverted!
        ([-1.0, 0.0, 0.0], [b3, b0, t0]),
        ([1.0, 0.0, 0.0], [b3, t3, t0]),
    ];

    let mut ascii_stl = String::from("solid open_cube\n");
    for (n, verts) in facets {
        let _ = writeln!(ascii_stl, "  facet normal {} {} {}", n[0], n[1], n[2]);
        ascii_stl.push_str("    outer loop\n");
        for v in verts {
            let _ = writeln!(ascii_stl, "      vertex {} {} {}", v[0], v[1], v[2]);
        }
        ascii_stl.push_str("    endloop\n  endfacet\n");
    }
    ascii_stl.push_str("endsolid open_cube\n");

    // Import with welding and winding repair enabled, but leave the missing top face open.
    let open_model = Model::from_stl_bytes(
        ascii_stl.as_bytes(),
        ImportOptions {
            fill_holes: false,
            fix_winding: true,
            ..Default::default()
        },
    )?;
    assert_eq!(open_model.mesh().faces.len(), 10);

    // Non-mutating repair preview detects the 1 missing face and confirms closure.
    let preview = open_model.inspect_repair(&RepairOptions::default())?;
    assert_eq!(preview.filled_holes, 1, "{preview:?}");
    assert!(preview.is_closed_solid, "{preview:?}");
    assert_eq!(preview.boundary_edges, 0, "{preview:?}");
    assert_eq!(open_model.mesh().faces.len(), 10);

    // Commit atomic repair, verify watertight volume ~= 8.0, and confirm undo restores 10 faces.
    let mut repaired = open_model.repair_default()?;
    assert!(repaired.mesh().faces.len() > 10);
    assert_eq!(repaired.self_intersections()?, 0);
    let vol = repaired.signed_volume()?;
    assert!((vol - 8.0).abs() < 1e-3, "expected volume ~8.0, got {vol}");

    assert!(repaired.undo()?);
    assert_eq!(repaired.mesh().faces.len(), 10);

    // Also verify one-shot default import welds, fixes the inverted triangle, and caps the hole.
    let one_shot = Model::from_stl_bytes(ascii_stl.as_bytes(), ImportOptions::default())?;
    assert_eq!(one_shot.self_intersections()?, 0);
    let one_shot_vol = one_shot.signed_volume()?;
    assert!(
        (one_shot_vol - 8.0).abs() < 1e-3,
        "expected one-shot volume ~8.0, got {one_shot_vol}"
    );

    Ok(())
}

#[test]
fn auto_rig_spine_chain_pose_clip_and_skinned_glb() -> Result<()> {
    use std::collections::BTreeMap;

    let column = Model::box_solid([1.0, 1.0, 4.0])?
        .subdivide(2)?
        .auto_rig_preset(RigPreset::SpineChain, Some(4), AutoSkinOptions::default())?
        .smooth_skin_weights(2, 0.4)?;

    let def = column
        .skin_definition()
        .expect("auto_rig_preset should attach a skin definition");
    assert_eq!(def.bones.len(), 4);
    let bend_bone = def.bones[2].name.clone();

    let bend_deltas = BTreeMap::from([(bend_bone, ([0.0, 0.0, 0.0], [0.0, 12.0, 0.0]))]);
    let pose_report = column.test_pose(&bend_deltas)?;
    assert!(
        pose_report.geometry_valid,
        "expected 12 deg Y-bend pose to remain geometrically valid: {pose_report:?}"
    );

    let animated =
        column.add_animation_clip("sway", vec![(0.0, BTreeMap::new()), (1.0, bend_deltas)])?;

    let glb_bytes = animated.to_skinned_glb_bytes()?;
    assert_eq!(&glb_bytes[0..4], b"glTF");
    let summary = mesh_model::character_skin::verify_skinned_glb(&glb_bytes)
        .expect("verify_skinned_glb must parse generated skinned GLB");
    assert_eq!(summary.joint_count, 4);
    assert_eq!(summary.animation_count, 1);
    assert!(summary.vertex_count > 0);

    let json_len = u32::from_le_bytes(glb_bytes[12..16].try_into().unwrap()) as usize;
    let doc: serde_json::Value =
        serde_json::from_slice(&glb_bytes[20..20 + json_len]).expect("GLB JSON chunk must parse");

    let skins = doc["skins"]
        .as_array()
        .expect("skinned GLB must contain skins");
    assert_eq!(skins.len(), 1, "expected 1 skin: {doc}");
    assert_eq!(
        skins[0]["joints"].as_array().map(Vec::len),
        Some(4),
        "expected 4 joints in skin: {doc}"
    );

    let animations = doc["animations"]
        .as_array()
        .expect("skinned GLB must contain animations");
    assert!(
        animations.iter().any(|anim| anim["name"] == "sway"),
        "expected 'sway' animation clip in GLB: {doc}"
    );

    let attrs = &doc["meshes"][0]["primitives"][0]["attributes"];
    assert!(
        attrs.get("JOINTS_0").is_some(),
        "skinned primitive missing JOINTS_0: {attrs}"
    );
    assert!(
        attrs.get("WEIGHTS_0").is_some(),
        "skinned primitive missing WEIGHTS_0: {attrs}"
    );

    Ok(())
}

#[test]
fn auto_rig_biped_and_skinned_engine_asset_buffers() -> Result<()> {
    let hero = Model::box_solid([1.2, 0.8, 2.0])?
        .subdivide(2)?
        .auto_rig_preset(RigPreset::Biped, None, AutoSkinOptions::default())?;

    let skinned = hero.to_skinned_engine_asset("hero")?;
    assert_valid_engine_mesh(&skinned.asset.lod0, skinned.asset.materials.len());
    assert_eq!(skinned.bones.len(), 13);
    assert_eq!(skinned.joints.len(), skinned.asset.lod0.positions.len());
    assert_eq!(skinned.weights.len(), skinned.asset.lod0.positions.len());

    let bone_count = skinned.bones.len() as u16;
    for (idx, (j, w)) in skinned.joints.iter().zip(&skinned.weights).enumerate() {
        let sum: f32 = w.iter().sum();
        assert!(
            (sum - 1.0).abs() < 1e-4,
            "vertex {idx}: expected normalized weight sum ~1.0, got {sum} ({w:?})"
        );
        for (&joint, &weight) in j.iter().zip(w) {
            assert!(weight.is_finite() && weight >= 0.0);
            if weight > 0.0 {
                assert!(
                    joint < bone_count,
                    "vertex {idx}: joint index {joint} out of range ({bone_count})"
                );
            }
        }
    }

    for (i, bone) in skinned.bones.iter().enumerate() {
        assert_eq!(bone.index, i as u32);
        assert!(bone.inverse_bind_matrix.iter().all(|v| v.is_finite()));
        if let Some(parent) = bone.parent {
            assert!(parent < bone.index);
        }
    }

    Ok(())
}

#[test]
fn instanced_world_scene_scatter_and_engine_scene_export() -> Result<()> {
    let divs = 12_u32;
    let grid = (divs + 1) as usize;
    let mut heights = Vec::with_capacity(grid * grid);
    for row in 0..grid {
        let v = row as f32 / divs as f32;
        for col in 0..grid {
            let u = col as f32 / divs as f32;
            let h = 0.6 * (u * std::f32::consts::TAU).sin() * (v * std::f32::consts::PI).sin()
                + 0.25 * (v * std::f32::consts::TAU).cos();
            heights.push(h);
        }
    }

    let terrain = Model::heightfield([24.0, 24.0], [divs, divs], heights, Some(-2.0))?
        .assign_material_all(
            "glade_grass",
            PbrMaterial::new("glade_grass", [0.24, 0.42, 0.18, 1.0]).roughness(0.9),
        )?;

    let boulder = Model::box_solid([0.8, 0.8, 0.7])?
        .subdivide(1)?
        .sculpt_noise(SculptNoiseKind::RockFacet, 0.06, 2.0, 3, 7, None)?
        .assign_material_all(
            "glade_rock",
            PbrMaterial::new("glade_rock", [0.44, 0.43, 0.40, 1.0]).roughness(0.88),
        )?;

    let cabin = Model::box_solid([3.0, 2.5, 2.2])?
        .translate([0.0, 0.0, 1.1])?
        .assign_material_all(
            "cabin_timber",
            PbrMaterial::new("cabin_timber", [0.48, 0.32, 0.18, 1.0]).roughness(0.8),
        )?;

    let tree = Model::cylinder(0.25, 2.6, 10)?
        .translate([0.0, 0.0, 1.3])?
        .assign_material_all(
            "pine_trunk",
            PbrMaterial::new("pine_trunk", [0.34, 0.24, 0.15, 1.0]).roughness(0.85),
        )?;

    let scene = Scene::new("primitive_glade")
        .set_terrain("terrain", &terrain)?
        .add_asset("cabin", &cabin)?
        .add_asset("rock", &boulder)?
        .add_asset("tree", &tree)?
        .place_on_terrain(
            "cabin_main",
            "cabin",
            "structures",
            [0.0, 0.0],
            [0.0, 0.0, 15.0],
            [1.0, 1.0, 1.0],
            0.05,
        )?
        .add_exclusion_circle([0.0, 0.0], 3.0)
        .scatter_on_terrain(
            "rocks",
            "rock",
            ScatterOptions {
                seed: 101,
                min_spacing: 2.0,
                max_instances: 12,
                align_to_normal: 0.75,
                sink_offset: 0.05,
                ..ScatterOptions::default()
            },
        )?
        .scatter_on_terrain(
            "trees",
            "tree",
            ScatterOptions {
                seed: 202,
                min_spacing: 2.5,
                max_instances: 12,
                align_to_normal: 0.0,
                sink_offset: 0.05,
                ..ScatterOptions::default()
            },
        )?;

    assert_eq!(scene.prototype_count(), 4);
    assert!(
        scene.instance_count() >= 10,
        "expected at least 10 placed instances, got {}",
        scene.instance_count()
    );

    let mut rock_count = 0usize;
    let mut tree_count = 0usize;
    for inst in scene.instances() {
        if inst.layer == "rocks" || inst.layer == "trees" {
            let dist = inst.translation[0].hypot(inst.translation[1]);
            assert!(
                dist >= 3.0 - 1e-4,
                "scattered instance '{}' at {:?} violates exclusion radius 3.0 (dist={dist})",
                inst.name,
                inst.translation
            );
            if inst.layer == "rocks" {
                rock_count += 1;
            } else {
                tree_count += 1;
            }
        }
    }
    assert!(rock_count > 0, "expected at least one scattered rock");
    assert!(tree_count > 0, "expected at least one scattered tree");

    let glb_bytes = scene.to_glb_bytes()?;
    assert_eq!(&glb_bytes[0..4], b"glTF");
    let summary: SceneGlbSummary = mesh_model::scene::verify_scene_glb(&glb_bytes)?;
    assert_eq!(summary.mesh_count, 4);
    assert_eq!(summary.instance_node_count, scene.instance_count());
    assert!(summary.material_count >= 4);

    let glb_check = mesh_model::export_checks::check_glb_bytes(&glb_bytes)
        .expect("scene GLB check must parse generated bundle");
    assert_eq!(glb_check["ok"], serde_json::json!(true), "{glb_check}");

    let engine_scene = scene.to_engine_scene()?;
    assert_eq!(engine_scene.name, "primitive_glade");
    assert_eq!(engine_scene.prototypes.len(), 4);
    assert_eq!(engine_scene.instances.len(), scene.instance_count());
    let (lo, hi) = engine_scene.bounds;
    for axis in 0..3 {
        assert!(lo[axis].is_finite() && hi[axis].is_finite() && lo[axis] < hi[axis]);
    }
    for proto in engine_scene.prototypes.values() {
        assert_valid_engine_mesh(&proto.lod0, proto.materials.len());
    }
    for inst in &engine_scene.instances {
        assert!(engine_scene.prototypes.contains_key(&inst.prototype));
        assert!(inst.matrix.iter().all(|v| v.is_finite()));
    }

    Ok(())
}

#[test]
fn synthesize_procedural_pbr_materials_and_embed_in_glb() -> Result<()> {
    let crate_model = Model::box_solid([2.0, 1.6, 1.4])?
        .chamfer_outer_caps(0.12)?
        .auto_smooth(35.0)?
        .smart_uv_unwrap(SmartUvOptions {
            angle_limit_deg: 45.0,
            margin: 0.02,
            ..SmartUvOptions::default()
        })?
        .synthesize_material(
            "hull_metal",
            MaterialSynthOptions {
                preset: MaterialPreset::PaintedMetal,
                resolution: 128,
                ..Default::default()
            },
        )?;

    let glb_bytes = crate_model.to_glb_bytes("painted_crate")?;
    assert_eq!(&glb_bytes[0..4], b"glTF");
    let check = mesh_model::export_checks::check_glb_bytes(&glb_bytes)
        .expect("check_glb_bytes must succeed on synthesized material GLB");
    assert_eq!(check["ok"], serde_json::json!(true), "{check}");

    let json_len = u32::from_le_bytes(glb_bytes[12..16].try_into().unwrap()) as usize;
    let doc: serde_json::Value =
        serde_json::from_slice(&glb_bytes[20..20 + json_len]).expect("GLB JSON chunk must parse");
    let images = doc["images"]
        .as_array()
        .expect("GLB must embed synthesized PBR images");
    assert_eq!(
        images.len(),
        4,
        "expected albedo, metallicRoughness, normal, and AO images: {doc}"
    );

    let mat0 = &doc["materials"][0];
    assert!(
        mat0["pbrMetallicRoughness"]["baseColorTexture"]["index"].is_u64(),
        "materials[0] missing baseColorTexture index: {mat0}"
    );
    assert!(
        mat0["pbrMetallicRoughness"]["metallicRoughnessTexture"]["index"].is_u64(),
        "materials[0] missing metallicRoughnessTexture index: {mat0}"
    );
    assert!(
        mat0["normalTexture"]["index"].is_u64(),
        "materials[0] missing normalTexture index: {mat0}"
    );
    assert!(
        mat0["occlusionTexture"]["index"].is_u64(),
        "materials[0] missing occlusionTexture index: {mat0}"
    );

    let stone_maps = crate_model.synthesize_material_maps(&MaterialSynthOptions {
        preset: MaterialPreset::WeatheredStone,
        resolution: 64,
        ..Default::default()
    })?;
    assert_eq!(stone_maps.resolution, 64);
    assert!(
        stone_maps.mean_metallic < 0.05,
        "expected WeatheredStone mean_metallic < 0.05, got {}",
        stone_maps.mean_metallic
    );
    assert!(
        stone_maps.coverage > 0.2,
        "expected WeatheredStone coverage > 0.2, got {}",
        stone_maps.coverage
    );

    // Also exercise automatic smart_uv_unwrap fallback on un-unwrapped primitives and stale PNG
    // pruning when re-synthesizing over a prior material.
    let resynthesized = Model::box_solid([1.0, 1.0, 1.0])?
        .synthesize_material(
            "stone_base",
            MaterialSynthOptions {
                preset: MaterialPreset::WeatheredStone,
                resolution: 64,
                ..Default::default()
            },
        )?
        .synthesize_material(
            "metal_recoat",
            MaterialSynthOptions {
                preset: MaterialPreset::PaintedMetal,
                resolution: 64,
                ..Default::default()
            },
        )?;
    let resynth_glb = resynthesized.to_glb_bytes("resynth_crate")?;
    let resynth_check = mesh_model::export_checks::check_glb_bytes(&resynth_glb)
        .expect("check_glb_bytes must succeed after auto-unwrap and re-synthesis");
    assert_eq!(
        resynth_check["ok"],
        serde_json::json!(true),
        "{resynth_check}"
    );

    Ok(())
}

#[test]
fn import_3mf_roundtrip_single_and_assembly() -> Result<()> {
    let bracket = Model::box_solid([3.0, 2.0, 1.5])?.chamfer_outer_caps(0.15)?;
    let (expected_lo, expected_hi) = bracket.bounds().expect("bracket must have bounds");

    let bytes = bracket.to_3mf_bytes("bracket", ThreeMfUnit::Millimeter)?;
    let imported = Model::from_3mf_bytes(&bytes, ImportOptions::default())?;

    assert_eq!(imported.self_intersections()?, 0);
    let (lo, hi) = imported
        .bounds()
        .expect("imported 3MF bracket must have bounds");
    for axis in 0..3 {
        assert!(
            (lo[axis] - expected_lo[axis]).abs() < 1e-3,
            "bracket min[{axis}] = {}, expected {}",
            lo[axis],
            expected_lo[axis]
        );
        assert!(
            (hi[axis] - expected_hi[axis]).abs() < 1e-3,
            "bracket max[{axis}] = {}, expected {}",
            hi[axis],
            expected_hi[axis]
        );
    }

    let faces_before = imported.mesh().faces.len();
    let subdivided = imported.subdivide(1)?;
    assert!(subdivided.mesh().faces.len() > faces_before);
    assert_eq!(subdivided.self_intersections()?, 0);
    assert!(subdivided.signed_volume()? > 0.0);

    // Multi-part Assembly: base + lid placed above with gap = 0.2.
    let base = Model::box_solid([4.0, 3.0, 1.0])?;
    let lid = Model::box_solid([3.0, 2.0, 0.6])?;
    let mut assembly = Assembly::new();
    assembly
        .add_part("base", &base)?
        .add_part("lid", &lid)?
        .place("base", "base", [0.0, 0.0, 0.0], [0.0, 0.0, 0.0])?
        .place_above("lid", "lid", "base", 0.2)?;

    let asm_3mf = assembly.to_3mf_bytes(ThreeMfUnit::Millimeter)?;
    let asm_imported = Model::from_3mf_bytes(&asm_3mf, ImportOptions::default())?;
    assert_eq!(asm_imported.self_intersections()?, 0);

    // base spans [-2, 2] x [-1.5, 1.5] x [-0.5, 0.5];
    // lid sits at z in [0.7, 1.3] -> combined z in [-0.5, 1.3].
    let (asm_lo, asm_hi) = asm_imported
        .bounds()
        .expect("imported 3MF assembly must have bounds");
    let expected_asm_lo = [-2.0_f32, -1.5, -0.5];
    let expected_asm_hi = [2.0_f32, 1.5, 1.3];
    for axis in 0..3 {
        assert!(
            (asm_lo[axis] - expected_asm_lo[axis]).abs() < 1e-3,
            "assembly min[{axis}] = {}, expected {}",
            asm_lo[axis],
            expected_asm_lo[axis]
        );
        assert!(
            (asm_hi[axis] - expected_asm_hi[axis]).abs() < 1e-3,
            "assembly max[{axis}] = {}, expected {}",
            asm_hi[axis],
            expected_asm_hi[axis]
        );
    }

    Ok(())
}

#[test]
fn synthesize_top_coat_snow_and_moss_directional_layering() -> Result<()> {
    let crate_model = Model::box_solid([2.0, 1.6, 1.4])?
        .chamfer_outer_caps(0.12)?
        .auto_smooth(35.0)?
        .smart_uv_unwrap(SmartUvOptions {
            angle_limit_deg: 45.0,
            margin: 0.02,
            ..SmartUvOptions::default()
        })?;

    let bare_metal_opts = MaterialSynthOptions {
        preset: MaterialPreset::PaintedMetal,
        resolution: 128,
        wear_amount: 0.85,
        ..Default::default()
    };
    let bare_metal_maps = crate_model.synthesize_material_maps(&bare_metal_opts)?;

    let snow_metal_opts = MaterialSynthOptions {
        top_coat: Some(TopCoatKind::Snow),
        top_coat_amount: 0.9,
        top_coat_threshold: 0.25,
        ..bare_metal_opts
    };
    let snow_metal_maps = crate_model.synthesize_material_maps(&snow_metal_opts)?;

    assert!(
        snow_metal_maps.mean_metallic < bare_metal_maps.mean_metallic * 0.92,
        "expected Snow top coat to drop PaintedMetal mean_metallic significantly: snow={}, bare={}",
        snow_metal_maps.mean_metallic,
        bare_metal_maps.mean_metallic
    );
    assert!(
        snow_metal_maps.mean_roughness > bare_metal_maps.mean_roughness + 0.04,
        "expected Snow top coat to increase PaintedMetal mean_roughness: snow={}, bare={}",
        snow_metal_maps.mean_roughness,
        bare_metal_maps.mean_roughness
    );
    assert_ne!(snow_metal_maps.albedo_png, bare_metal_maps.albedo_png);
    assert_ne!(snow_metal_maps.normal_png, bare_metal_maps.normal_png);
    assert_eq!(snow_metal_maps.ao_png, bare_metal_maps.ao_png);

    let bare_stone_opts = MaterialSynthOptions {
        preset: MaterialPreset::WeatheredStone,
        resolution: 64,
        ..Default::default()
    };
    let bare_stone_maps = crate_model.synthesize_material_maps(&bare_stone_opts)?;

    let moss_stone_opts = MaterialSynthOptions {
        top_coat: Some(TopCoatKind::Moss),
        top_coat_amount: 0.85,
        top_coat_threshold: 0.35,
        ..bare_stone_opts
    };
    let moss_stone_maps = crate_model.synthesize_material_maps(&moss_stone_opts)?;

    assert_eq!(moss_stone_maps.resolution, 64);
    assert!(
        moss_stone_maps.mean_metallic < 0.01,
        "expected WeatheredStone + Moss mean_metallic < 0.01, got {}",
        moss_stone_maps.mean_metallic
    );
    assert!(
        moss_stone_maps.mean_roughness > 0.75,
        "expected WeatheredStone + Moss mean_roughness > 0.75, got {}",
        moss_stone_maps.mean_roughness
    );
    assert_ne!(moss_stone_maps.albedo_png, bare_stone_maps.albedo_png);
    assert_ne!(moss_stone_maps.normal_png, bare_stone_maps.normal_png);
    assert_eq!(moss_stone_maps.ao_png, bare_stone_maps.ao_png);

    let snow_crate = crate_model.synthesize_material("snow_hull", snow_metal_opts)?;
    let snow_glb = snow_crate.to_glb_bytes("snow_hull_crate")?;
    assert_eq!(&snow_glb[0..4], b"glTF");
    let snow_check = mesh_model::export_checks::check_glb_bytes(&snow_glb)
        .expect("check_glb_bytes must succeed on snow top-coat GLB");
    assert_eq!(snow_check["ok"], serde_json::json!(true), "{snow_check}");

    let json_len = u32::from_le_bytes(snow_glb[12..16].try_into().unwrap()) as usize;
    let doc: serde_json::Value =
        serde_json::from_slice(&snow_glb[20..20 + json_len]).expect("GLB JSON chunk must parse");
    let images = doc["images"]
        .as_array()
        .expect("GLB must embed synthesized PBR images");
    assert_eq!(
        images.len(),
        4,
        "expected 4 embedded PBR images (albedo, metallicRoughness, normal, AO): {doc}"
    );
    let mat0 = &doc["materials"][0];
    assert!(mat0["pbrMetallicRoughness"]["baseColorTexture"]["index"].is_u64());
    assert!(mat0["pbrMetallicRoughness"]["metallicRoughnessTexture"]["index"].is_u64());
    assert!(mat0["normalTexture"]["index"].is_u64());
    assert!(mat0["occlusionTexture"]["index"].is_u64());

    let moss_stone_crate = snow_crate.synthesize_material("mossy_stone", moss_stone_opts)?;
    let moss_glb = moss_stone_crate.to_glb_bytes("mossy_stone_crate")?;
    assert_eq!(&moss_glb[0..4], b"glTF");
    let moss_check = mesh_model::export_checks::check_glb_bytes(&moss_glb)
        .expect("check_glb_bytes must succeed on mossy stone top-coat GLB");
    assert_eq!(moss_check["ok"], serde_json::json!(true), "{moss_check}");
    let moss_json_len = u32::from_le_bytes(moss_glb[12..16].try_into().unwrap()) as usize;
    let moss_doc: serde_json::Value = serde_json::from_slice(&moss_glb[20..20 + moss_json_len])
        .expect("moss GLB JSON chunk must parse");
    assert_eq!(
        moss_doc["images"].as_array().map(Vec::len),
        Some(4),
        "expected 4 embedded PBR images in mossy stone GLB: {moss_doc}"
    );

    Ok(())
}

#[test]
fn phase22_procedural_clips_morph_targets_and_skinned_engine_asset() -> Result<()> {
    let mut model = Model::box_solid([1.2, 0.8, 2.0])?
        .subdivide(2)?
        .auto_rig_preset(RigPreset::Biped, None, AutoSkinOptions::default())?;

    model
        .add_procedural_clip(AnimationPreset::IdleBreathe, 2.0, 1.0, None)?
        .add_procedural_clip(AnimationPreset::WindSway, 1.5, 0.8, Some("breeze"))?;

    model
        .add_procedural_morph_target(MorphPreset::Inflate, "breathe_chest", 0.3)?
        .add_procedural_morph_target(MorphPreset::DamageDent, "hit_dent", 0.25)?;

    let deformed_variant = Model::box_solid([1.2, 0.8, 2.0])?
        .subdivide(2)?
        .scale([1.06, 1.04, 1.08])?;
    model.add_morph_target_from_mesh(deformed_variant.mesh(), "hero_taper_scale", 1e-5)?;

    let skinned = model.to_skinned_engine_asset("phase22_hero")?;
    assert_valid_engine_mesh(&skinned.asset.lod0, skinned.asset.materials.len());
    assert_eq!(skinned.bones.len(), 13);
    assert_eq!(skinned.joints.len(), skinned.asset.lod0.positions.len());
    assert_eq!(skinned.weights.len(), skinned.asset.lod0.positions.len());

    assert_eq!(skinned.morph_targets.len(), 3);
    let expected_morph_names = ["breathe_chest", "hit_dent", "hero_taper_scale"];
    for (mt, expected_name) in skinned.morph_targets.iter().zip(expected_morph_names) {
        assert_eq!(mt.name, expected_name);
        assert_eq!(mt.position_deltas.len(), skinned.asset.lod0.positions.len());
        assert_eq!(mt.normal_deltas.len(), skinned.asset.lod0.positions.len());
        assert!(
            mt.position_deltas
                .iter()
                .all(|d| d.iter().all(|v| v.is_finite())),
            "morph target '{}' contains non-finite position deltas",
            mt.name
        );
        assert!(
            mt.normal_deltas
                .iter()
                .all(|d| d.iter().all(|v| v.is_finite())),
            "morph target '{}' contains non-finite normal deltas",
            mt.name
        );
        let has_nonzero = mt
            .position_deltas
            .iter()
            .any(|d| d[0] != 0.0 || d[1] != 0.0 || d[2] != 0.0);
        assert!(
            has_nonzero,
            "morph target '{}' must have at least one non-zero position delta",
            mt.name
        );
    }

    assert_eq!(skinned.clips.len(), 2);
    assert_eq!(skinned.clips[0].name, "idle_breathe");
    assert_eq!(skinned.clips[1].name, "breeze");
    for clip in &skinned.clips {
        assert!(
            clip.keys.len() >= 5,
            "expected clip '{}' to have >= 5 keyframes, got {}",
            clip.name,
            clip.keys.len()
        );
    }

    let glb_bytes = model.to_skinned_glb_bytes()?;
    assert_eq!(&glb_bytes[0..4], b"glTF");
    let summary = mesh_model::character_skin::verify_skinned_glb(&glb_bytes)
        .expect("verify_skinned_glb must parse Phase 22 skinned GLB");
    assert_eq!(summary.joint_count, 13);
    assert_eq!(summary.animation_count, 2);
    assert!(summary.vertex_count > 0);

    let json_len = u32::from_le_bytes(glb_bytes[12..16].try_into().unwrap()) as usize;
    let doc: serde_json::Value =
        serde_json::from_slice(&glb_bytes[20..20 + json_len]).expect("GLB JSON chunk must parse");

    let weights = doc["meshes"][0]["weights"]
        .as_array()
        .expect("skinned GLB meshes[0].weights must be an array");
    assert_eq!(weights.len(), 3, "expected 3 morph weights in GLB: {doc}");

    let target_names = doc["meshes"][0]["extras"]["targetNames"]
        .as_array()
        .expect("skinned GLB meshes[0].extras.targetNames must be an array");
    assert_eq!(
        target_names,
        &vec![
            serde_json::json!("breathe_chest"),
            serde_json::json!("hit_dent"),
            serde_json::json!("hero_taper_scale"),
        ],
        "unexpected meshes[0].extras.targetNames in GLB: {doc}"
    );

    let targets = doc["meshes"][0]["primitives"][0]["targets"]
        .as_array()
        .expect("skinned GLB primitive 0 missing morph targets");
    assert_eq!(
        targets.len(),
        3,
        "expected 3 morph targets on primitive 0: {doc}"
    );

    let animations = doc["animations"]
        .as_array()
        .expect("skinned GLB missing animations");
    assert_eq!(animations.len(), 2, "expected 2 animations in GLB: {doc}");

    Ok(())
}

#[test]
fn phase24_glb_lossless_roundtrip_and_isotropic_remesh() -> Result<()> {
    // 1. Textured GLB roundtrip: synthesize_material (4 PNGs) -> to_glb_bytes -> Model::import_bytes -> re-export cleanly.
    let textured = Model::box_solid([2.0, 1.6, 1.4])?
        .chamfer_outer_caps(0.12)?
        .auto_smooth(35.0)?
        .synthesize_material(
            "hull_panel",
            MaterialSynthOptions {
                preset: MaterialPreset::ScifiPanel,
                resolution: 64,
                ..Default::default()
            },
        )?;
    let textured_glb = textured.to_glb_bytes("panel_crate")?;
    let imported_textured =
        Model::import_bytes(&textured_glb, Some("glb"), ImportOptions::default())?;
    assert_eq!(
        imported_textured.embedded_textures().len(),
        4,
        "expected 4 embedded PNG textures to survive GLB import"
    );
    for (uri, png_bytes) in imported_textured.embedded_textures() {
        assert!(
            png_bytes.starts_with(b"\x89PNG\r\n\x1a\n"),
            "embedded texture '{uri}' missing PNG magic header"
        );
    }
    let reexported_textured_glb = imported_textured.to_glb_bytes("panel_crate_roundtrip")?;
    let reexported_check = mesh_model::export_checks::check_glb_bytes(&reexported_textured_glb)
        .expect("check_glb_bytes must parse re-exported textured GLB");
    assert_eq!(
        reexported_check["ok"],
        serde_json::json!(true),
        "{reexported_check}"
    );
    let tex_json_len =
        u32::from_le_bytes(reexported_textured_glb[12..16].try_into().unwrap()) as usize;
    let tex_doc: serde_json::Value =
        serde_json::from_slice(&reexported_textured_glb[20..20 + tex_json_len])
            .expect("re-exported textured GLB JSON chunk must parse");
    assert_eq!(
        tex_doc["images"].as_array().map(Vec::len),
        Some(4),
        "expected 4 embedded images after GLB roundtrip re-export: {tex_doc}"
    );

    // 2. Skinned + animated + morphed GLB roundtrip:
    //    auto_rig + add_procedural_clip + add_procedural_morph_target -> to_skinned_glb_bytes ->
    //    Model::import_bytes -> to_skinned_engine_asset -> re-export cleanly.
    let mut rigged = Model::box_solid([1.0, 1.0, 3.0])?
        .subdivide(2)?
        .auto_rig_preset(RigPreset::SpineChain, Some(4), AutoSkinOptions::default())?;
    rigged
        .add_procedural_clip(AnimationPreset::IdleBreathe, 2.0, 0.8, None)?
        .add_procedural_morph_target(MorphPreset::Inflate, "breathe_puff", 0.25)?;

    let orig_skinned = rigged.to_skinned_engine_asset("orig_rig")?;
    let skinned_glb = rigged.to_skinned_glb_bytes()?;

    let imported_rig = Model::import_bytes(&skinned_glb, Some("glb"), ImportOptions::default())?;
    let imported_def = imported_rig
        .skin_definition()
        .expect("imported skinned GLB must attach skin definition");
    assert_eq!(imported_def.bones.len(), orig_skinned.bones.len());
    assert_eq!(imported_def.clips.len(), orig_skinned.clips.len());
    assert_eq!(
        imported_def.morph_targets.len(),
        orig_skinned.morph_targets.len()
    );

    let recovered = imported_rig.to_skinned_engine_asset("recovered_rig")?;
    assert_valid_engine_mesh(&recovered.asset.lod0, recovered.asset.materials.len());
    assert_eq!(recovered.bones.len(), orig_skinned.bones.len());
    for (rec_bone, orig_bone) in recovered.bones.iter().zip(&orig_skinned.bones) {
        assert_eq!(rec_bone.name, orig_bone.name);
        assert_eq!(rec_bone.parent, orig_bone.parent);
    }
    assert_eq!(recovered.clips.len(), orig_skinned.clips.len());
    assert_eq!(recovered.clips[0].name, orig_skinned.clips[0].name);
    assert_eq!(
        recovered.morph_targets.len(),
        orig_skinned.morph_targets.len()
    );
    assert_eq!(
        recovered.morph_targets[0].name,
        orig_skinned.morph_targets[0].name
    );

    let reexported_skinned_glb = imported_rig.to_skinned_glb_bytes()?;
    let summary = mesh_model::character_skin::verify_skinned_glb(&reexported_skinned_glb)
        .expect("verify_skinned_glb must parse re-exported skinned GLB");
    assert_eq!(summary.joint_count, orig_skinned.bones.len());
    assert_eq!(summary.animation_count, orig_skinned.clips.len());
    assert!(summary.vertex_count > 0);

    // 3. Isotropic surface remesher: stretched box [4.0, 1.0, 0.5] -> uniform mesh (>100 tris,
    //    closed solid, valid GLB export, and undoable back to the 6-face box).
    let mut bar = Model::box_solid([4.0, 1.0, 0.5])?;
    let stats = bar.remesh_with_report(IsotropicRemeshOptions {
        target_edge_length: Some(0.4),
        iterations: 4,
        ..IsotropicRemeshOptions::default()
    })?;
    assert!(
        stats.output_triangles > 100,
        "expected > 100 remeshed triangles, got {} ({stats:?})",
        stats.output_triangles
    );
    assert_eq!(bar.triangle_count()?, stats.output_triangles);
    assert_eq!(bar.self_intersections()?, 0);
    assert_eq!(bar.euler_characteristic(), 2);
    let vol = bar.signed_volume()?;
    assert!(
        (vol - 2.0).abs() < 0.1,
        "expected remeshed closed-solid volume ~2.0, got {vol}"
    );
    let remeshed_glb = bar.to_glb_bytes("remeshed_bar")?;
    let remeshed_check = mesh_model::export_checks::check_glb_bytes(&remeshed_glb)
        .expect("check_glb_bytes must parse remeshed GLB");
    assert_eq!(
        remeshed_check["ok"],
        serde_json::json!(true),
        "{remeshed_check}"
    );

    // Verify fluent `Model::remesh(&mut self, ..)` chaining and full undo back to 6 faces.
    bar.remesh(IsotropicRemeshOptions {
        target_edge_length: Some(0.5),
        iterations: 2,
        ..IsotropicRemeshOptions::default()
    })?;
    assert!(bar.undo()?);
    assert!(bar.undo()?);
    assert_eq!(bar.mesh().faces.len(), 6);

    Ok(())
}

#[test]
fn phase25_projected_decals_and_single_draw_call_assembly_atlas() -> Result<()> {
    // 1. Projected 3D PBR decals on a beveled box vs. undecaled baseline.
    let beveled = Model::box_solid([2.4, 1.8, 1.4])?
        .chamfer_outer_caps(0.12)?
        .auto_smooth(35.0)?
        .smart_uv_unwrap(SmartUvOptions {
            angle_limit_deg: 45.0,
            margin: 0.02,
            ..SmartUvOptions::default()
        })?;

    let base_opts = MaterialSynthOptions {
        preset: MaterialPreset::ScifiPanel,
        resolution: 128,
        ..MaterialSynthOptions::default()
    };
    let baseline_maps = beveled.synthesize_material_maps(&base_opts)?;

    let decaled_opts = MaterialSynthOptions {
        decals: vec![
            DecalSpec {
                kind: DecalKind::BoltRing,
                position: [1.2, 0.0, 0.0],
                normal: [1.0, 0.0, 0.0],
                radius: 0.42,
                depth: 0.65,
                opacity: 1.0,
                ..DecalSpec::default()
            },
            DecalSpec {
                kind: DecalKind::CarvedRune,
                position: [0.0, 0.9, 0.0],
                normal: [0.0, 1.0, 0.0],
                radius: 0.45,
                depth: 0.75,
                opacity: 1.0,
                color: Some([0.20, 0.85, 0.95]),
                ..DecalSpec::default()
            },
            DecalSpec {
                kind: DecalKind::WarningStripe,
                position: [0.0, -0.9, 0.0],
                normal: [0.0, -1.0, 0.0],
                radius: 0.45,
                depth: 0.55,
                opacity: 1.0,
                ..DecalSpec::default()
            },
        ],
        ..base_opts
    };
    let decaled_maps = beveled.synthesize_material_maps(&decaled_opts)?;
    assert_ne!(
        decaled_maps.albedo_png, baseline_maps.albedo_png,
        "projected decals must visibly alter synthesized albedo PNG bytes"
    );
    assert_ne!(
        decaled_maps.normal_png, baseline_maps.normal_png,
        "projected decals must visibly alter synthesized tangent-space normal PNG bytes"
    );

    let decaled_model = beveled.synthesize_material("decaled_hull", decaled_opts)?;
    let decaled_glb = decaled_model.to_glb_bytes("decaled_crate")?;
    assert_eq!(&decaled_glb[0..4], b"glTF");
    let decaled_check = mesh_model::export_checks::check_glb_bytes(&decaled_glb)
        .expect("check_glb_bytes must parse decaled GLB bundle");
    assert_eq!(
        decaled_check["ok"],
        serde_json::json!(true),
        "{decaled_check}"
    );
    let decaled_json_len = u32::from_le_bytes(decaled_glb[12..16].try_into().unwrap()) as usize;
    let decaled_doc: serde_json::Value =
        serde_json::from_slice(&decaled_glb[20..20 + decaled_json_len])
            .expect("decaled GLB JSON chunk must parse");
    assert_eq!(
        decaled_doc["images"].as_array().map(Vec::len),
        Some(4),
        "expected 4 embedded PBR PNGs in decaled GLB: {decaled_doc}"
    );
    assert_eq!(
        decaled_doc["textures"].as_array().map(Vec::len),
        Some(4),
        "expected 4 textures in decaled GLB: {decaled_doc}"
    );

    // 2. Single-draw-call 3-part Assembly texture atlas bake (`base`, `lid`, `boss`).
    let base = Model::box_solid([2.0, 2.0, 1.0])?;
    let lid = Model::box_solid([1.8, 1.8, 0.3])?;
    let boss = Model::cylinder(0.35, 0.4, 16)?;

    let mut assembly = Assembly::new();
    assembly
        .add_part("base", &base)?
        .add_part("lid", &lid)?
        .add_part("boss", &boss)?
        .place("base_0", "base", [0.0, 0.0, 0.0], [0.0, 0.0, 0.0])?
        .place_above("lid_0", "lid", "base_0", 0.05)?
        .place_above("boss_0", "boss", "lid_0", 0.05)?;

    let part_presets = std::collections::BTreeMap::from([
        (
            "base".to_owned(),
            MaterialSynthOptions {
                preset: MaterialPreset::Concrete,
                ..MaterialSynthOptions::default()
            },
        ),
        (
            "lid".to_owned(),
            MaterialSynthOptions {
                preset: MaterialPreset::BrushedMetal,
                ..MaterialSynthOptions::default()
            },
        ),
        (
            "boss".to_owned(),
            MaterialSynthOptions {
                preset: MaterialPreset::PaintedMetal,
                ..MaterialSynthOptions::default()
            },
        ),
    ]);

    let atlas_opts = AssemblyAtlasOptions {
        resolution: 128,
        material_name: "phase25_assembly_atlas".into(),
        part_presets,
        ..AssemblyAtlasOptions::default()
    };
    let report = assembly.bake_atlas(&atlas_opts)?;
    assert_eq!(report.part_count, 3);
    assert_eq!(report.instance_count, 3);
    assert_eq!(report.resolution, 128);
    assert_eq!(report.uv_overlaps, 0);
    assert_eq!(report.embedded_textures.len(), 4);
    assert!(report.total_triangles > 0);
    assert!(
        report.uv_coverage > 0.2,
        "expected atlas uv_coverage > 0.2, got {}",
        report.uv_coverage
    );

    let atlas_check = mesh_model::export_checks::check_glb_bytes(&report.glb_bytes)
        .expect("check_glb_bytes must parse assembly atlas GLB");
    assert_eq!(atlas_check["ok"], serde_json::json!(true), "{atlas_check}");

    let atlas_json_len = u32::from_le_bytes(report.glb_bytes[12..16].try_into().unwrap()) as usize;
    let atlas_doc: serde_json::Value =
        serde_json::from_slice(&report.glb_bytes[20..20 + atlas_json_len])
            .expect("atlas GLB JSON chunk must parse");
    let meshes = atlas_doc["meshes"]
        .as_array()
        .expect("atlas GLB missing meshes");
    assert_eq!(meshes.len(), 1, "expected 1 merged mesh: {atlas_doc}");
    assert_eq!(
        meshes[0]["primitives"].as_array().map(Vec::len),
        Some(1),
        "expected 1 primitive (single draw call): {atlas_doc}"
    );
    assert_eq!(
        atlas_doc["materials"].as_array().map(Vec::len),
        Some(1),
        "expected 1 shared atlas material: {atlas_doc}"
    );
    assert_eq!(
        atlas_doc["images"].as_array().map(Vec::len),
        Some(4),
        "expected 4 embedded PBR PNG images: {atlas_doc}"
    );

    Ok(())
}

#[test]
fn phase26_vertex_colors_terrain_carving_catenary_and_foliage_cards() -> Result<()> {
    // 1. Rolling terrain heightfield -> carve a river channel with vertex color splatting ->
    //    verify CarvePathStats, undo/redo, and COLOR_0 attribute in exported GLB.
    let nx = 10usize;
    let ny = 10usize;
    let mut heights = Vec::with_capacity((nx + 1) * (ny + 1));
    for y in 0..=ny {
        let v = y as f64 / ny as f64;
        for x in 0..=nx {
            let u = x as f64 / nx as f64;
            let h = 1.2
                * (0.55 * (u * std::f64::consts::TAU).sin() * (v * std::f64::consts::PI).sin()
                    + 0.30 * ((2.0 * u + v) * std::f64::consts::PI).cos()
                    + 0.15 * (v * std::f64::consts::TAU).cos());
            heights.push(h as f32);
        }
    }

    let mut terrain = Model::heightfield([12.0, 12.0], [nx as u32, ny as u32], heights, None)?;
    let carve_stats = terrain.carve_terrain_path_with_report(&CarvePathOptions {
        kind: CarveKind::River,
        points: vec![[-5.0, 0.0], [0.0, 0.5], [5.0, 0.0]],
        width: 2.0,
        bank_falloff: 1.5,
        depth: 0.6,
        target_elevation: None,
        paint_vertex_colors: true,
    })?;
    assert!(
        carve_stats.modified_vertices > 0,
        "expected modified_vertices > 0, got {carve_stats:?}"
    );
    assert!(
        carve_stats.min_delta_z < -0.1,
        "expected river carve min_delta_z < -0.1, got {}",
        carve_stats.min_delta_z
    );
    assert!(
        carve_stats.painted_vertex_colors,
        "expected painted_vertex_colors == true"
    );
    assert_eq!(terrain.self_intersections()?, 0);

    let terrain_glb = terrain.to_glb_bytes("carved_river_terrain")?;
    assert_eq!(&terrain_glb[0..4], b"glTF");
    let terrain_check = mesh_model::export_checks::check_glb_bytes(&terrain_glb)
        .expect("check_glb_bytes must parse carved terrain GLB");
    assert_eq!(
        terrain_check["ok"],
        serde_json::json!(true),
        "{terrain_check}"
    );
    let terrain_json_len = u32::from_le_bytes(terrain_glb[12..16].try_into().unwrap()) as usize;
    let terrain_doc: serde_json::Value =
        serde_json::from_slice(&terrain_glb[20..20 + terrain_json_len])
            .expect("carved terrain GLB JSON chunk must parse");
    assert!(
        terrain_doc["meshes"][0]["primitives"][0]["attributes"]
            .get("COLOR_0")
            .and_then(serde_json::Value::as_u64)
            .is_some(),
        "expected COLOR_0 attribute in carved terrain GLB: {terrain_doc}"
    );

    // Verify undo/redo on carve_terrain_path and material/texture preservation on bake_vertex_colors.
    assert!(terrain.undo()?);
    assert!(terrain.mesh().game_attributes.colors.is_empty());
    assert!(terrain.redo()?);
    assert!(!terrain.mesh().game_attributes.colors.is_empty());

    let mut beveled = Model::box_solid([2.0, 1.6, 1.2])?
        .chamfer_outer_caps(0.12)?
        .synthesize_material(
            "vcolor_hull",
            MaterialSynthOptions {
                preset: MaterialPreset::BrushedMetal,
                resolution: 64,
                ..MaterialSynthOptions::default()
            },
        )?;
    assert_eq!(beveled.embedded_textures().len(), 4);
    let vc_stats = beveled.bake_vertex_colors_with_report(&VertexColorOptions {
        mode: VertexColorMode::PackedUtility,
        ..VertexColorOptions::default()
    })?;
    assert!(vc_stats.colored_faces > 0);
    assert!(vc_stats.colored_vertices > 0);
    assert_eq!(
        beveled.embedded_textures().len(),
        4,
        "bake_vertex_colors must preserve embedded textures"
    );
    let vc_glb = beveled.to_glb_bytes("vcolor_box")?;
    let vc_check = mesh_model::export_checks::check_glb_bytes(&vc_glb)
        .expect("check_glb_bytes must parse vertex-colored GLB");
    assert_eq!(vc_check["ok"], serde_json::json!(true), "{vc_check}");
    let vc_json_len = u32::from_le_bytes(vc_glb[12..16].try_into().unwrap()) as usize;
    let vc_doc: serde_json::Value = serde_json::from_slice(&vc_glb[20..20 + vc_json_len])
        .expect("vertex-colored GLB JSON must parse");
    assert!(
        vc_doc["meshes"][0]["primitives"][0]["attributes"]
            .get("COLOR_0")
            .and_then(serde_json::Value::as_u64)
            .is_some(),
        "expected COLOR_0 attribute in vertex-colored box GLB: {vc_doc}"
    );
    assert_eq!(
        vc_doc["images"].as_array().map(Vec::len),
        Some(4),
        "expected preserved 4 embedded PNG textures after bake_vertex_colors: {vc_doc}"
    );

    // 2. Catenary cables (`SmoothTube` and `ChainLinks`) -> valid closed meshes & GLB PASS.
    for (label, style) in [
        ("catenary_smooth_tube", CableStyle::SmoothTube),
        ("catenary_chain_links", CableStyle::ChainLinks),
    ] {
        let cable = Model::catenary_cable(&CatenaryCableOptions {
            start: [-2.0, 0.0, 2.0],
            end: [2.0, 0.0, 2.0],
            sag: 0.6,
            style,
            ..CatenaryCableOptions::default()
        })?;
        assert!(cable.triangle_count()? > 0, "{label}: expected triangles");
        assert_eq!(
            cable.self_intersections()?,
            0,
            "{label}: expected 0 self-intersections"
        );
        assert!(
            cable.signed_volume()? > 0.0,
            "{label}: expected positive closed solid volume"
        );
        let mut edge_incidence = std::collections::BTreeMap::<[VertexId; 2], usize>::new();
        for face in cable.mesh().faces.values() {
            for (i, j) in face.boundary_corner_pairs()? {
                let a = face.vertices[i];
                let b = face.vertices[j];
                let key = if a < b { [a, b] } else { [b, a] };
                *edge_incidence.entry(key).or_insert(0) += 1;
            }
        }
        let boundary_edges = edge_incidence.values().filter(|&&c| c == 1).count();
        assert_eq!(
            boundary_edges, 0,
            "{label}: expected closed manifold with 0 boundary edges"
        );

        let cable_glb = cable.to_glb_bytes(label)?;
        assert_eq!(&cable_glb[0..4], b"glTF");
        let cable_check = mesh_model::export_checks::check_glb_bytes(&cable_glb)
            .expect("check_glb_bytes must parse catenary cable GLB");
        assert_eq!(
            cable_check["ok"],
            serde_json::json!(true),
            "{label}: {cable_check}"
        );
    }

    // 3. Alpha-cutout foliage cards (`FernCluster`, 128px) -> embedded RGBA PNG + MASK doubleSided GLB.
    let fern = Model::foliage_cards(&FoliageCardOptions {
        kind: FoliageCardKind::FernCluster,
        texture_resolution: 128,
        ..FoliageCardOptions::default()
    })?;
    assert!(fern.triangle_count()? > 0);
    assert_eq!(fern.self_intersections()?, 0);
    assert_eq!(fern.embedded_textures().len(), 1);

    let fern_glb = fern.to_glb_bytes("fern_cluster")?;
    assert_eq!(&fern_glb[0..4], b"glTF");
    let fern_check = mesh_model::export_checks::check_glb_bytes(&fern_glb)
        .expect("check_glb_bytes must parse foliage cards GLB");
    assert_eq!(fern_check["ok"], serde_json::json!(true), "{fern_check}");

    let fern_json_len = u32::from_le_bytes(fern_glb[12..16].try_into().unwrap()) as usize;
    let fern_doc: serde_json::Value = serde_json::from_slice(&fern_glb[20..20 + fern_json_len])
        .expect("foliage cards GLB JSON chunk must parse");
    assert_eq!(
        fern_doc["materials"][0]["alphaMode"],
        serde_json::json!("MASK"),
        "expected materials[0].alphaMode == 'MASK': {fern_doc}"
    );
    assert_eq!(
        fern_doc["materials"][0]["doubleSided"],
        serde_json::json!(true),
        "expected materials[0].doubleSided == true: {fern_doc}"
    );
    assert_eq!(
        fern_doc["images"].as_array().map(Vec::len),
        Some(1),
        "expected 1 embedded RGBA PNG image in foliage cards GLB: {fern_doc}"
    );

    Ok(())
}

#[test]
fn phase27_moldpack_roundtrip_vcolor_skinned_and_scene() -> Result<()> {
    // 1. Verify `EngineMesh::colors` is empty on uncolored assets and 1:1 on vertex-colored terrain.
    let uncolored = Model::box_solid([1.0, 1.0, 1.0])?.to_engine_asset("plain_box")?;
    assert_valid_engine_mesh(&uncolored.lod0, uncolored.materials.len());
    assert!(
        uncolored.lod0.colors.is_empty(),
        "uncolored EngineMesh must keep colors empty"
    );

    let nx = 10usize;
    let ny = 10usize;
    let mut heights = Vec::with_capacity((nx + 1) * (ny + 1));
    for y in 0..=ny {
        let v = y as f64 / ny as f64;
        for x in 0..=nx {
            let u = x as f64 / nx as f64;
            let h = 1.0
                * (0.55 * (u * std::f64::consts::TAU).sin() * (v * std::f64::consts::PI).sin()
                    + 0.25 * (v * std::f64::consts::TAU).cos());
            heights.push(h as f32);
        }
    }

    let river_path = vec![[-5.0_f32, 0.0], [0.0, 0.6], [5.0, -0.2]];
    let mut terrain_model =
        Model::heightfield([12.0, 12.0], [nx as u32, ny as u32], heights, Some(-2.0))?;
    terrain_model.carve_terrain_path(&CarvePathOptions {
        kind: CarveKind::River,
        points: river_path.clone(),
        width: 2.0,
        bank_falloff: 1.4,
        depth: 0.6,
        target_elevation: None,
        paint_vertex_colors: true,
    })?;
    terrain_model.bake_vertex_colors(&VertexColorOptions {
        mode: VertexColorMode::TerrainSplat,
        path_points: river_path,
        path_half_width: 1.0,
        path_falloff: 1.4,
        ..VertexColorOptions::default()
    })?;
    let river_terrain = terrain_model.to_engine_asset("river_terrain")?;
    assert_valid_engine_mesh(&river_terrain.lod0, river_terrain.materials.len());
    assert_eq!(
        river_terrain.lod0.colors.len(),
        river_terrain.lod0.positions.len(),
        "terrain EngineMesh must populate 1:1 COLOR_0 vertex colors"
    );
    assert!(
        river_terrain
            .lod0
            .colors
            .iter()
            .any(|c| (c[0] - c[1]).abs() > 1e-3 || (c[1] - c[2]).abs() > 1e-3),
        "terrain COLOR_0 splat must contain varied channel weights"
    );

    // 2. 4-PNG PBR decal monolith with LODs & convex collider.
    let monolith_model = Model::box_solid([1.4, 1.0, 2.6])?
        .chamfer_outer_caps(0.08)?
        .auto_smooth(35.0)?
        .smart_uv_unwrap(SmartUvOptions::default())?
        .synthesize_material(
            "monolith_stone",
            MaterialSynthOptions {
                preset: MaterialPreset::WeatheredStone,
                resolution: 64,
                top_coat: Some(TopCoatKind::Snow),
                decals: vec![DecalSpec {
                    kind: DecalKind::CarvedRune,
                    position: [0.0, 0.5, 0.0],
                    normal: [0.0, 1.0, 0.0],
                    radius: 0.4,
                    depth: 0.6,
                    opacity: 1.0,
                    color: Some([0.2, 0.85, 0.95]),
                    ..DecalSpec::default()
                }],
                ..MaterialSynthOptions::default()
            },
        )?
        .generate_lods(&[0.5, 0.25], LodMethod::Qem)?
        .fit_collision(AutoCollisionMode::ConvexHull, 1, 32, "monolith")?;
    let monolith = monolith_model.to_engine_asset("ruin_monolith")?;
    assert_eq!(monolith.embedded_textures.len(), 4);
    assert_eq!(monolith.lods.len(), 2);
    assert_eq!(monolith.colliders.len(), 1);
    assert!(monolith.lod0.colors.is_empty());

    // 3. Alpha-cutout foliage cards.
    let fern_model = Model::foliage_cards(&FoliageCardOptions {
        kind: FoliageCardKind::FernCluster,
        card_count: 4,
        texture_resolution: 64,
        ..FoliageCardOptions::default()
    })?;
    let fern = fern_model.to_engine_asset("fern_cards")?;
    assert_eq!(fern.embedded_textures.len(), 1);

    // 4. Rigged + morphed + animated Guardian character.
    let mut guardian_model = Model::box_solid([1.2, 0.8, 2.0])?
        .subdivide(2)?
        .auto_rig_preset(RigPreset::Biped, None, AutoSkinOptions::default())?;
    guardian_model
        .add_procedural_morph_target(MorphPreset::Inflate, "swell", 0.2)?
        .add_procedural_clip(AnimationPreset::IdleBreathe, 2.0, 0.8, None)?
        .add_procedural_clip(AnimationPreset::WalkCycle, 1.2, 0.6, None)?;
    let guardian = guardian_model.to_skinned_engine_asset("guardian")?;

    // 5. Instanced EngineScene referencing terrain, monolith, and fern prototypes.
    let engine_scene = Scene::new("primitive_biome_test")
        .set_terrain("river_terrain", &terrain_model)?
        .add_asset("ruin_monolith", &monolith_model)?
        .add_asset("fern_cards", &fern_model)?
        .place_on_terrain(
            "monolith_0",
            "ruin_monolith",
            "landmarks",
            [0.0, 3.0],
            [0.0, 0.0, 20.0],
            [1.0, 1.0, 1.0],
            0.05,
        )?
        .scatter_on_terrain(
            "foliage",
            "fern_cards",
            ScatterOptions {
                seed: 27,
                min_spacing: 2.0,
                max_instances: 6,
                align_to_normal: 0.3,
                sink_offset: 0.02,
                ..ScatterOptions::default()
            },
        )?
        .to_engine_scene()?;

    // 6. Build deterministic MOLDPAK1 buffer twice and verify byte-for-byte identity.
    let mut builder = MoldPackBuilder::new();
    builder
        .add_asset(&river_terrain)
        .add_asset(&monolith)
        .add_asset(&fern)
        .add_skinned_asset(&guardian)
        .add_scene(&engine_scene);

    let built = builder.build();
    let bytes_a = builder.to_bytes()?;
    let bytes_b = builder.to_bytes()?;
    assert_eq!(
        bytes_a, bytes_b,
        "MOLDPAK1 encoding must be deterministically reproducible byte-for-byte"
    );
    assert!(bytes_a.len() > MOLDPAK_HEADER_BYTES);
    assert_eq!(&bytes_a[0..8], MOLDPAK_MAGIC);

    let header = MoldPack::inspect_header(&bytes_a)?;
    assert_eq!(header.version, MOLDPAK_VERSION);
    assert_eq!(header.flags, MOLDPAK_FLAG_INDEXED);
    assert_eq!(header.asset_count, 4);
    assert_eq!(header.scene_count, 1);

    let decoded = MoldPack::from_bytes(&bytes_a)?;
    assert_eq!(
        decoded, built,
        "MOLDPAK1 decode must roundtrip bit-exactly to the built MoldPack"
    );

    // Explicit buffer checks on decoded assets and scene.
    let dec_terrain = decoded
        .assets
        .iter()
        .find(|a| a.name == "river_terrain")
        .expect("missing river_terrain");
    assert_eq!(
        dec_terrain.lods[0].positions.len(),
        river_terrain.lod0.positions.len()
    );
    assert_eq!(dec_terrain.lods[0].colors, river_terrain.lod0.colors);

    let dec_monolith = decoded
        .assets
        .iter()
        .find(|a| a.name == "ruin_monolith")
        .expect("missing ruin_monolith");
    assert_eq!(dec_monolith.lods.len(), 3);
    assert_eq!(dec_monolith.colliders.len(), 1);
    assert_eq!(dec_monolith.textures.len(), 4);
    assert!(dec_monolith.lods[0].colors.is_empty());

    let dec_guardian = decoded
        .assets
        .iter()
        .find(|a| a.name == "guardian")
        .expect("missing guardian");
    let dec_skin = dec_guardian
        .skin
        .as_ref()
        .expect("guardian skin must roundtrip");
    assert_eq!(dec_skin.bones.len(), guardian.bones.len());
    assert_eq!(dec_skin.joints, guardian.joints);
    assert_eq!(dec_skin.weights, guardian.weights);
    assert_eq!(dec_skin.morph_targets.len(), 1);
    assert_eq!(dec_skin.clips.len(), 2);

    assert_eq!(decoded.scenes.len(), 1);
    assert_eq!(
        decoded.scenes[0].instances.len(),
        engine_scene.instances.len()
    );

    // 7. File helper roundtrip (`write_file`, `inspect_moldpack`, `read_moldpack`).
    let tmp_path = std::env::temp_dir().join(format!(
        "mold_phase27_roundtrip_{}.moldpack",
        std::process::id()
    ));
    let written = builder.write_file(&tmp_path)?;
    assert_eq!(written, bytes_a.len());
    assert_eq!(inspect_moldpack(&tmp_path)?, header);
    assert_eq!(read_moldpack(&tmp_path)?, decoded);
    let _ = std::fs::remove_file(&tmp_path);

    // 8. Corruption rejection (payload bit-flip, bad magic, truncated header).
    let mut flipped = bytes_a.clone();
    let mid = MOLDPAK_HEADER_BYTES + (flipped.len() - MOLDPAK_HEADER_BYTES) / 2;
    flipped[mid] ^= 0xFF;
    assert!(
        MoldPack::from_bytes(&flipped).is_err(),
        "corrupted MOLDPAK1 payload must be rejected by FNV-1a64 checksum"
    );

    let mut bad_magic = bytes_a.clone();
    bad_magic[0] = b'X';
    assert!(MoldPack::inspect_header(&bad_magic).is_err());
    assert!(MoldPack::from_bytes(&bad_magic).is_err());
    assert!(MoldPack::from_bytes(&bytes_a[..16]).is_err());

    // 9. Lossless GLB COLOR_0 roundtrip (export terrain GLB -> import_glb_bytes -> EngineMesh::colors).
    let terrain_glb = terrain_model.to_glb_bytes("river_terrain")?;
    let reimported_terrain = Model::from_glb_bytes(&terrain_glb, ImportOptions::default())?;
    let reimported_asset = reimported_terrain.to_engine_asset("river_terrain_rt")?;
    assert_eq!(
        reimported_asset.lod0.colors.len(),
        reimported_asset.lod0.positions.len(),
        "GLB roundtrip must preserve 1:1 COLOR_0 vertex colors"
    );
    assert!(
        reimported_asset
            .lod0
            .colors
            .iter()
            .any(|c| (c[0] - c[1]).abs() > 1e-3 || (c[1] - c[2]).abs() > 1e-3),
        "re-imported GLB COLOR_0 splat must preserve varied channel weights"
    );

    Ok(())
}

#[test]
fn phase28_streaming_index_flush_atlas_sliver_remesh_and_foliage_roundtrip() -> mold::Result<()> {
    // 1. Streaming MOLDPAK1 index + lazy asset/scene file helpers + legacy unindexed decode.
    let nx = 8usize;
    let ny = 8usize;
    let mut heights = Vec::with_capacity((nx + 1) * (ny + 1));
    for y in 0..=ny {
        let v = y as f64 / ny as f64;
        for x in 0..=nx {
            let u = x as f64 / nx as f64;
            let h = 0.8 * (u * std::f64::consts::TAU).sin() * (v * std::f64::consts::PI).sin();
            heights.push(h as f32);
        }
    }
    let river_path = vec![[-4.0_f32, 0.0], [0.0, 0.5], [4.0, -0.2]];
    let mut terrain_model =
        Model::heightfield([10.0, 10.0], [nx as u32, ny as u32], heights, Some(-1.5))?;
    terrain_model.carve_terrain_path(&CarvePathOptions {
        kind: CarveKind::River,
        points: river_path.clone(),
        width: 1.8,
        bank_falloff: 1.2,
        depth: 0.5,
        target_elevation: None,
        paint_vertex_colors: true,
    })?;
    terrain_model.bake_vertex_colors(&VertexColorOptions {
        mode: VertexColorMode::TerrainSplat,
        path_points: river_path,
        path_half_width: 0.9,
        path_falloff: 1.2,
        ..VertexColorOptions::default()
    })?;
    let river_terrain = terrain_model.to_engine_asset("river_terrain")?;

    let fern_model = Model::foliage_cards(&FoliageCardOptions {
        kind: FoliageCardKind::FernCluster,
        card_count: 4,
        texture_resolution: 64,
        ..FoliageCardOptions::default()
    })?;
    let fern_cards = fern_model.to_engine_asset("fern_cards")?;

    let mut guardian_model = Model::box_solid([1.0, 0.7, 1.8])?
        .subdivide(2)?
        .auto_rig_preset(RigPreset::Biped, None, AutoSkinOptions::default())?;
    guardian_model
        .add_procedural_morph_target(MorphPreset::Inflate, "swell", 0.18)?
        .add_procedural_clip(AnimationPreset::IdleBreathe, 1.8, 0.7, None)?;
    let guardian = guardian_model.to_skinned_engine_asset("guardian")?;

    let engine_scene = Scene::new("primitive_glade")
        .set_terrain("river_terrain", &terrain_model)?
        .add_asset("fern_cards", &fern_model)?
        .place_on_terrain(
            "fern_0",
            "fern_cards",
            "foliage",
            [1.5, 1.5],
            [0.0, 0.0, 30.0],
            [1.0, 1.0, 1.0],
            0.02,
        )?
        .to_engine_scene()?;

    let mut pack_builder = MoldPackBuilder::new();
    pack_builder
        .add_asset(&river_terrain)
        .add_asset(&fern_cards)
        .add_skinned_asset(&guardian)
        .add_scene(&engine_scene);
    let built_pack = pack_builder.build();

    let tmp_path = std::env::temp_dir().join(format!(
        "mold_phase28_streaming_{}.moldpack",
        std::process::id()
    ));
    let written = pack_builder.write_file(&tmp_path)?;
    assert!(written > MOLDPAK_HEADER_BYTES);

    let full_pack = read_moldpack(&tmp_path)?;
    assert_eq!(full_pack, built_pack);

    let idx = inspect_moldpack_index(&tmp_path)?;
    assert_eq!(idx.header.version, MOLDPAK_VERSION);
    assert_eq!(idx.header.flags, MOLDPAK_FLAG_INDEXED);
    assert_eq!(idx.assets.len(), 3);
    assert_eq!(idx.scenes.len(), 1);
    assert_eq!(idx.scenes[0].name, "primitive_glade");
    for entry in idx.assets.iter().chain(idx.scenes.iter()) {
        assert!(entry.byte_offset as usize >= MOLDPAK_HEADER_BYTES);
        assert!(entry.byte_len > 0);
        assert!((entry.byte_offset + entry.byte_len) as usize <= written);
    }

    let lazy_terrain = load_moldpack_asset(&tmp_path, "river_terrain")?;
    let lazy_guardian = load_moldpack_asset(&tmp_path, "guardian")?;
    let lazy_scene = load_moldpack_scene(&tmp_path, "primitive_glade")?;
    let _ = std::fs::remove_file(&tmp_path);

    let full_terrain = full_pack
        .assets
        .iter()
        .find(|a| a.name == "river_terrain")
        .expect("river_terrain in full pack");
    let full_guardian = full_pack
        .assets
        .iter()
        .find(|a| a.name == "guardian")
        .expect("guardian in full pack");
    assert_eq!(&lazy_terrain, full_terrain);
    assert_eq!(&lazy_guardian, full_guardian);
    assert_eq!(&lazy_scene, &full_pack.scenes[0]);

    // Legacy unindexed v1 (`flags == 0`) still decodes identically.
    let unindexed_bytes = built_pack.to_bytes_unindexed()?;
    let unindexed_hdr = MoldPack::inspect_header(&unindexed_bytes)?;
    assert_eq!(unindexed_hdr.version, MOLDPAK_VERSION);
    assert_eq!(unindexed_hdr.flags, 0);
    assert_eq!(MoldPack::from_bytes(&unindexed_bytes)?, built_pack);

    // 2. Exact flush `gap = 0.0` assembly mating + single-draw-call texture atlas bake.
    let base_box = Model::box_solid([2.0, 2.0, 0.8])?;
    let top_box = Model::box_solid([1.2, 1.2, 0.6])?;
    let mut assembly = Assembly::new();
    assembly
        .add_part("base", &base_box)?
        .add_part("cap", &top_box)?
        .place("base_0", "base", [0.0, 0.0, 0.0], [0.0, 0.0, 0.0])?
        .place_above("cap_0", "cap", "base_0", 0.0)?;

    let atlas_report = assembly.bake_atlas(&AssemblyAtlasOptions {
        resolution: 128,
        material_name: "phase28_flush_atlas".into(),
        ..AssemblyAtlasOptions::default()
    })?;
    assert_eq!(atlas_report.part_count, 2);
    assert_eq!(atlas_report.instance_count, 2);
    assert_eq!(atlas_report.uv_overlaps, 0);
    assert_eq!(atlas_report.embedded_textures.len(), 4);

    let atlas_check = mesh_model::export_checks::check_glb_bytes(&atlas_report.glb_bytes)
        .expect("check_glb_bytes must parse flush atlas GLB");
    assert_eq!(atlas_check["ok"], serde_json::json!(true), "{atlas_check}");
    let atlas_json_len =
        u32::from_le_bytes(atlas_report.glb_bytes[12..16].try_into().unwrap()) as usize;
    let atlas_doc: serde_json::Value =
        serde_json::from_slice(&atlas_report.glb_bytes[20..20 + atlas_json_len])
            .expect("flush atlas GLB JSON chunk must parse");
    assert_eq!(atlas_doc["materials"].as_array().map(Vec::len), Some(1));
    assert_eq!(
        atlas_doc["meshes"][0]["primitives"]
            .as_array()
            .map(Vec::len),
        Some(1),
        "expected 1 draw call in flush atlas GLB: {atlas_doc}"
    );

    // 3. Sliver-safe isotropic remeshing on a stretched chamfered box.
    let mut remesh_model = Model::box_solid([2.4, 0.25, 0.25])?.chamfer_outer_caps(0.04)?;
    let remesh_stats = remesh_model.remesh_with_report(IsotropicRemeshOptions {
        target_edge_length: Some(0.18),
        iterations: 4,
        feature_angle_deg: 35.0,
        ..IsotropicRemeshOptions::default()
    })?;
    assert!(remesh_stats.output_triangles > 0);
    assert!(
        mesh_model::validate(remesh_model.mesh()).is_ok(),
        "sliver-safe remeshed solid must remain valid"
    );

    // 4. Alpha-cutout foliage cards `.glb` roundtrip via `Model::from_glb_bytes`.
    let fern_glb = fern_model.to_glb_bytes("fern_cluster")?;
    let reimported_fern = Model::from_glb_bytes(
        &fern_glb,
        ImportOptions {
            allow_self_intersections: true,
            ..ImportOptions::default()
        },
    )?;
    let reimported_fern_asset = reimported_fern.to_engine_asset("fern_cluster_rt")?;
    assert_valid_engine_mesh(
        &reimported_fern_asset.lod0,
        reimported_fern_asset.materials.len(),
    );
    assert_eq!(reimported_fern_asset.materials.len(), 1);
    assert_eq!(
        reimported_fern_asset.materials[0].alpha_mode,
        Some(AlphaMode::Mask)
    );
    assert!(reimported_fern_asset.materials[0].double_sided);
    assert_eq!(reimported_fern_asset.embedded_textures.len(), 1);
    let png_bytes = reimported_fern_asset
        .embedded_textures
        .values()
        .next()
        .expect("embedded fern PNG");
    assert!(
        png_bytes.starts_with(b"\x89PNG\r\n\x1a\n"),
        "expected valid PNG header on re-imported foliage card texture"
    );

    Ok(())
}

#[test]
fn phase29_tiled_terrain_modular_kit_ragdoll_ik_and_blending() -> mold::Result<()> {
    use std::collections::BTreeMap;

    // 1. 2x2 river-carved COLOR_0 tiled streaming terrain with zero seam cracks & indexed MOLDPAK1.
    let terrain = build_tiled_terrain(&TiledTerrainOptions {
        tiles_x: 2,
        tiles_y: 2,
        tile_size: 8.0,
        subdivisions_per_tile: 8,
        height_scale: 1.6,
        seed: 42,
        origin: [0.0, 0.0, 0.0],
        carve_kind: Some(CarveKind::River),
        path_points: vec![[-7.5, -2.5], [0.0, 0.6], [7.5, 2.5]],
        path_width: 2.0,
        path_depth: 0.9,
        path_bank_slope: 0.75,
        vertex_color_mode: Some(VertexColorMode::TerrainSplat),
        material_preset: MaterialPreset::WeatheredStone,
        top_coat: Some(TopCoatKind::Moss),
        texture_resolution: 64,
        lod_ratios: vec![0.5],
        build_colliders: true,
        scene_name: "phase29_river_valley".into(),
    })?;
    assert_eq!(terrain.tiles.len(), 4);
    assert!(
        terrain.max_seam_pos_error < 1e-5,
        "expected zero terrain seam position error, got {}",
        terrain.max_seam_pos_error
    );
    assert!(
        terrain.max_seam_color_error < 1e-5,
        "expected zero terrain seam COLOR_0 error, got {}",
        terrain.max_seam_color_error
    );
    assert_eq!(terrain.embedded_textures.len(), 4);

    let terrain_bytes = terrain.pack.to_bytes()?;
    let terrain_idx = MoldPack::inspect_index(&terrain_bytes)?;
    assert_eq!(terrain_idx.header.flags, MOLDPAK_FLAG_INDEXED);
    assert_eq!(terrain_idx.assets.len(), 4);
    assert_eq!(terrain_idx.scenes.len(), 1);
    let lazy_tile = MoldPack::load_asset_by_name(&terrain_bytes, "tile_1_0")?;
    let full_terrain_pack = MoldPack::from_bytes(&terrain_bytes)?;
    let full_tile = full_terrain_pack
        .assets
        .iter()
        .find(|a| a.name == "tile_1_0")
        .expect("tile_1_0 in full terrain pack");
    assert_eq!(&lazy_tile, full_tile);
    assert_eq!(lazy_tile.textures.len(), 4);
    assert_eq!(
        lazy_tile.lods[0].colors.len(),
        lazy_tile.lods[0].positions.len()
    );

    // 2. 7-piece 1-draw-call modular level kit with shared 4-PNG PBR GLB & indexed MOLDPAK1.
    let kit = build_modular_kit(&ModularKitOptions {
        grid_size: 2.0,
        wall_height: 3.0,
        wall_thickness: 0.35,
        pieces: ModularPieceKind::all(),
        material_preset: MaterialPreset::WeatheredStone,
        top_coat: Some(TopCoatKind::Moss),
        top_coat_amount: 0.35,
        texture_resolution: 64,
        material_name: "phase29_ruin_trim".into(),
        scene_name: "phase29_courtyard".into(),
    })?;
    assert_eq!(kit.pieces.len(), 7);
    assert_eq!(kit.embedded_textures.len(), 4);

    let kit_glb_check = mesh_model::export_checks::check_glb_bytes(&kit.single_draw_call_glb)
        .expect("check_glb_bytes must parse modular kit GLB");
    assert_eq!(
        kit_glb_check["ok"],
        serde_json::json!(true),
        "{kit_glb_check}"
    );
    let kit_json_len =
        u32::from_le_bytes(kit.single_draw_call_glb[12..16].try_into().unwrap()) as usize;
    let kit_doc: serde_json::Value =
        serde_json::from_slice(&kit.single_draw_call_glb[20..20 + kit_json_len])
            .expect("modular kit GLB JSON chunk must parse");
    assert_eq!(kit_doc["materials"].as_array().map(Vec::len), Some(1));
    assert_eq!(
        kit_doc["meshes"][0]["primitives"].as_array().map(Vec::len),
        Some(1)
    );
    assert_eq!(kit_doc["images"].as_array().map(Vec::len), Some(4));

    let kit_bytes = kit.pack.to_bytes()?;
    let kit_idx = MoldPack::inspect_index(&kit_bytes)?;
    assert_eq!(kit_idx.header.flags, MOLDPAK_FLAG_INDEXED);
    assert_eq!(kit_idx.assets.len(), 7);
    assert_eq!(kit_idx.scenes.len(), 1);
    let lazy_stairs = MoldPack::load_asset_by_name(&kit_bytes, "kit_stairs")?;
    let full_kit_pack = MoldPack::from_bytes(&kit_bytes)?;
    let full_stairs = full_kit_pack
        .assets
        .iter()
        .find(|a| a.name == "kit_stairs")
        .expect("kit_stairs in full kit pack");
    assert_eq!(&lazy_stairs, full_stairs);
    assert_eq!(lazy_stairs.materials.len(), 1);
    assert_eq!(lazy_stairs.textures.len(), 4);

    // 3. Model::fit_ragdoll, Model::blend_clips, evaluate_clip_pose, blend_poses_masked,
    //    Model::extract_root_motion, and solve_two_bone_ik.
    let mut hero = Model::box_solid([1.2, 0.8, 2.0])?
        .subdivide(2)?
        .auto_rig_preset(RigPreset::Biped, None, AutoSkinOptions::default())?;
    hero.add_procedural_clip(AnimationPreset::IdleBreathe, 2.0, 0.8, None)?
        .add_procedural_clip(AnimationPreset::WalkCycle, 1.2, 0.7, None)?;

    let ragdoll = hero.fit_ragdoll(RagdollOptions::default())?;
    assert_eq!(ragdoll.capsules.len(), 13);
    assert!(ragdoll.total_mass_kg.is_finite() && ragdoll.total_mass_kg > 0.0);
    assert!(ragdoll.capsules[0].joint_limit.is_none());
    assert!(
        ragdoll.capsules[1..]
            .iter()
            .all(|c| c.joint_limit.is_some())
    );

    hero.blend_clips("idle_breathe", "walk_cycle", 0.5, "walk_idle_50", 9)?;
    let def = hero.skin_definition().expect("hero skin definition");
    assert_eq!(def.clips.len(), 3);
    let idle_pose = evaluate_clip_pose(&def.bones, &def.clips[0], 0.5, true)?;
    let walk_pose = evaluate_clip_pose(&def.bones, &def.clips[1], 0.3, true)?;
    let mut upper_mask = BTreeMap::new();
    upper_mask.insert(1usize, 0.25_f32);
    upper_mask.insert(2usize, 0.25_f32);
    let masked_pose = blend_poses_masked(&idle_pose, &walk_pose, &upper_mask, 0.8)?;
    assert_eq!(masked_pose.local_transforms.len(), def.bones.len());

    // Add a translating root-motion clip and extract its horizontal displacement into an in-place clip.
    let root_name = def.bones[0].name.clone();
    let mut hero_rm = hero.add_animation_clip(
        "stride_forward",
        vec![
            (0.0, BTreeMap::new()),
            (
                1.0,
                BTreeMap::from([(root_name, ([0.0, 0.85, 0.05], [0.0, 0.0, 0.0]))]),
            ),
        ],
    )?;
    let motion = hero_rm.extract_root_motion("stride_forward", 0)?;
    assert!(
        (motion.horizontal_distance - 0.85).abs() < 1e-4,
        "expected horizontal_distance ~0.85, got {}",
        motion.horizontal_distance
    );
    assert!(
        (motion.vertical_delta - 0.05).abs() < 1e-4,
        "expected vertical_delta ~0.05, got {}",
        motion.vertical_delta
    );
    let in_place = hero_rm
        .skin_definition()
        .expect("skin definition after root motion extraction")
        .clips
        .iter()
        .find(|c| c.name == "stride_forward")
        .expect("stride_forward clip present");
    let start_xy = in_place.keys[0].pose.local_transforms[0].translation;
    let end_xy = in_place.keys[1].pose.local_transforms[0].translation;
    assert!((end_xy[0] - start_xy[0]).abs() < 1e-5);
    assert!((end_xy[1] - start_xy[1]).abs() < 1e-5);

    let ik = solve_two_bone_ik(
        [0.0, 0.0, 1.0],
        [0.0, 0.05, 0.5],
        [0.0, 0.0, 0.0],
        [0.0, 0.15, 0.2],
        [0.0, 1.0, 0.0],
    )?;
    assert!(
        ik.reach_error < 1e-4,
        "expected analytic 2-bone IK reach_error < 1e-4, got {}",
        ik.reach_error
    );
    assert!(!ik.clamped);

    Ok(())
}

#[test]
fn phase30_character_mirror_weld_hair_weight_transfer_facial_morphs_and_audit() -> mold::Result<()>
{
    // 1. Half-body on +X -> mirror_weld(X) into watertight symmetric solid + undo/redo check.
    let mut half_body = Model::box_solid([0.35, 0.30, 1.80])?.translate([0.175, 0.0, 0.90])?;
    let mirror_rep = half_body.mirror_weld(MirrorWeldOptions::default())?;
    assert!(mirror_rep.closed_manifold);
    assert_eq!(mirror_rep.source_faces, 5);
    assert_eq!(mirror_rep.mirrored_faces, 5);
    assert_eq!(mirror_rep.welded_center_vertices, 4);
    let (mir_lo, mir_hi) = half_body.bounds().expect("mirrored bounds");
    assert!((mir_lo[0] - (-0.35)).abs() < 1e-4);
    assert!((mir_hi[0] - 0.35).abs() < 1e-4);
    assert!(half_body.undo()?);
    assert_eq!(half_body.mesh().faces.len(), 6);
    assert!(half_body.redo()?);
    assert_eq!(half_body.mesh().faces.len(), 10);

    // 2. Subdivide + ground on Z = 0 -> Biped rig, clips, all 7 facial morphs (including
    //    mirror_morph_target blink_l -> blink_r), and mirror_skin_weights.
    let mut hero = half_body.subdivide(2)?;
    let (lo, _) = hero.bounds().expect("subdivided hero bounds");
    if lo[2].abs() > 1e-6 {
        hero = hero.translate([0.0, 0.0, -lo[2]])?;
    }
    let (hero_lo, hero_hi) = hero.bounds().expect("grounded hero bounds");
    let hero_height = hero_hi[2] - hero_lo[2];

    let mut hero = hero.auto_rig_preset(RigPreset::Biped, None, AutoSkinOptions::default())?;
    hero.add_procedural_clip(AnimationPreset::IdleBreathe, 2.0, 0.80, None)?
        .add_procedural_clip(AnimationPreset::WalkCycle, 1.2, 0.65, None)?
        .add_procedural_morph_target(MorphPreset::Smile, "smile", 0.75)?
        .add_procedural_morph_target(MorphPreset::Snarl, "snarl", 0.65)?
        .add_procedural_morph_target(MorphPreset::Shock, "shock", 0.65)?
        .add_procedural_morph_target(MorphPreset::MouthOpen, "mouth_open", 0.75)?
        .add_procedural_morph_target(MorphPreset::CheekPuff, "cheek_puff", 0.75)?
        .add_procedural_morph_target(MorphPreset::BlinkL, "blink_l", 0.80)?
        .mirror_morph_target("blink_l", "blink_r", 1e-3)?;

    let mw_rep = hero.mirror_skin_weights(MirrorWeightsOptions::default())?;
    assert_eq!(mw_rep.paired_bones, 8);
    assert!(mw_rep.mirrored_vertices > 0);
    assert!(mw_rep.centerline_vertices > 0);
    assert!(mw_rep.max_mirror_match_distance < 1e-4);

    let hero_def = hero.skin_definition().expect("hero skin definition");
    assert_eq!(hero_def.bones.len(), 13);
    assert_eq!(hero_def.clips.len(), 2);
    assert_eq!(hero_def.morph_targets.len(), 7);
    let hero_skinned = hero.to_skinned_engine_asset("phase30_hero")?;
    assert_eq!(hero_skinned.morph_targets.len(), 7);
    for mt in &hero_skinned.morph_targets {
        assert_eq!(
            mt.position_deltas.len(),
            hero_skinned.asset.lod0.positions.len()
        );
    }

    // 3. Fitted bodysuit shell -> transfer_skin_weights_from(SmoothNearestSurface) + skinned GLB.
    let mut garment = Model::box_solid([0.92, 0.50, hero_height + 0.44])?
        .subdivide(2)?
        .translate([0.0, 0.0, hero_lo[2] + 0.5 * hero_height])?;
    let xfer_rep = garment.transfer_skin_weights_from(&hero, WeightTransferOptions::default())?;
    assert_eq!(xfer_rep.transferred_vertices, garment.mesh().vertices.len());
    assert_eq!(xfer_rep.mode, WeightTransferMode::SmoothNearestSurface);
    assert!(xfer_rep.max_surface_distance > 0.0);
    let garment_def = garment.skin_definition().expect("garment skin definition");
    assert_eq!(garment_def.bones.len(), 13);
    assert_eq!(garment_def.clips.len(), 2);
    let garment_glb = garment.to_skinned_glb_bytes()?;
    let garment_summary = mesh_model::character_skin::verify_skinned_glb(&garment_glb)?;
    assert_eq!(garment_summary.joint_count, 13);
    assert_eq!(garment_summary.animation_count, 2);

    // 4. Rigid helmet prop -> 100% bound to "head" bone via attach_rigid_to_bone.
    let head_z = hero_lo[2] + 0.90 * hero_height;
    let bones = hero_def.bones.clone();
    let mut helmet = Model::box_solid([0.34, 0.34, 0.28])?
        .subdivide(1)?
        .translate([0.0, 0.0, head_z])?;
    helmet.attach_rigid_to_bone(&bones, "head")?;
    let helmet_def = helmet.skin_definition().expect("helmet rigid skin");
    let head_idx = bones.iter().position(|b| b.name == "head").unwrap() as u32;
    assert!(
        helmet_def
            .weights
            .iter()
            .all(|w| w.len() == 1 && w[0].bone == head_idx && (w[0].weight - 1.0).abs() < 1e-6)
    );

    // 5. Surface-snapped AlphaCards hair + StylizedClumps beard via Model::character_hair.
    let hair_cards = Model::character_hair(
        HairOptions {
            style: HairStyle::SweptBack,
            geometry_mode: HairGeometryMode::AlphaCards,
            head_center: [0.0, 0.0, head_z],
            head_radius: 0.14,
            strand_count: 14,
            texture_resolution: 64,
            seed: 30,
            ..HairOptions::default()
        },
        Some(&hero),
    )?;
    assert_eq!(hair_cards.embedded_textures().len(), 1);
    assert!(hair_cards.triangle_count()? > 0);
    let hair_glb = hair_cards.to_glb_bytes("swept_hair")?;
    assert_eq!(&hair_glb[0..4], b"glTF");
    let hair_json_len = u32::from_le_bytes(hair_glb[12..16].try_into().unwrap()) as usize;
    let hair_doc: serde_json::Value = serde_json::from_slice(&hair_glb[20..20 + hair_json_len])
        .expect("hair GLB JSON chunk must parse");
    assert_eq!(
        hair_doc["materials"][0]["alphaMode"],
        serde_json::json!("MASK")
    );
    assert_eq!(
        hair_doc["materials"][0]["doubleSided"],
        serde_json::json!(true)
    );
    assert_eq!(hair_doc["images"].as_array().map(Vec::len), Some(1));

    let beard_clumps = Model::character_hair(
        HairOptions {
            style: HairStyle::Beard,
            geometry_mode: HairGeometryMode::StylizedClumps,
            head_center: [0.0, 0.0, head_z],
            head_radius: 0.14,
            strand_count: 10,
            seed: 31,
            ..HairOptions::default()
        },
        Some(&hero),
    )?;
    assert!(beard_clumps.triangle_count()? > 0);
    assert_eq!(beard_clumps.self_intersections()?, 0);
    let beard_glb = beard_clumps.to_glb_bytes("hero_beard")?;
    let beard_check = mesh_model::export_checks::check_glb_bytes(&beard_glb)
        .expect("check_glb_bytes must parse beard clumps GLB");
    assert_eq!(beard_check["ok"], serde_json::json!(true), "{beard_check}");

    // 6. Quantitative character readiness audit on body and fitted garment.
    let audit = hero.audit_character(None, CharacterAuditOptions::default())?;
    assert!(audit.is_grounded, "expected grounded body: {audit:?}");
    assert!(audit.watertight, "expected watertight body: {audit:?}");
    assert!(
        audit.animation_ready,
        "expected animation_ready body: {audit:?}"
    );
    assert!(
        audit.symmetry_max_error < 1e-4,
        "expected X=0 symmetric body, got {}",
        audit.symmetry_max_error
    );
    assert_eq!(audit.bone_count, 13);
    assert_eq!(audit.morph_count, 7);
    assert_eq!(audit.clip_count, 2);
    assert!(!audit.pose_stress_samples.is_empty());
    assert!(audit.pose_stress_samples.iter().all(|s| s.valid));

    let garment_audit = garment.audit_character(Some(&hero), CharacterAuditOptions::default())?;
    assert!(
        garment_audit.animation_ready,
        "expected animation_ready garment: {garment_audit:?}"
    );
    assert_eq!(
        garment_audit.garment_poke_through_vertices,
        Some(0),
        "expected 0 garment poke-through vertices: {garment_audit:?}"
    );

    Ok(())
}

#[test]
fn phase31_parametric_base_sdf_garment_shell_posed_preview_and_extended_moldpack()
-> mold::Result<()> {
    use std::collections::BTreeMap;

    // 1. SDF smooth-blend organic sculpt with labeled primitives.
    let sdf_nodes = vec![
        SdfNode {
            kind: SdfPrimitiveKind::Ellipsoid {
                center: [0.0, 0.0, 0.50],
                radii: [0.22, 0.18, 0.28],
                rotation_deg: [0.0, 0.0, 0.0],
            },
            op: SdfBoolOp::SmoothUnion,
            blend_radius: 0.06,
            mirror_x: false,
            label: Some("body".into()),
        },
        SdfNode {
            kind: SdfPrimitiveKind::Capsule {
                start: [0.18, 0.0, 0.62],
                end: [0.42, 0.0, 0.42],
                radius_start: 0.08,
                radius_end: 0.06,
            },
            op: SdfBoolOp::SmoothUnion,
            blend_radius: 0.05,
            mirror_x: true,
            label: Some("arms".into()),
        },
    ];
    let (sdf_model, sdf_res) = Model::sdf_sculpt_with_result(
        &sdf_nodes,
        SdfBlendOptions {
            resolution: 20,
            ground_z: true,
            ..SdfBlendOptions::default()
        },
    )?;
    assert!(sdf_res.vertex_count > 100);
    assert!(sdf_res.triangle_count > 100);
    assert!(sdf_res.node_labels.contains_key("body"));
    assert!(sdf_res.node_labels.contains_key("arms"));
    assert!(mesh_model::validate(sdf_model.mesh()).is_ok());
    let (sdf_lo, _) = sdf_model.bounds().expect("sdf bounds");
    assert!(sdf_lo[2].abs() < 1e-4, "expected grounded sdf mesh");

    // 2. Parametric Heroic A-pose character base with semantic face roles & sockets.
    let (mut hero, base_res) = Model::character_base(CharacterBaseOptions {
        archetype: CharacterArchetype::Heroic,
        pose: CharacterPose::APose,
        ..CharacterBaseOptions::default()
    })?;
    assert!(base_res.symmetry_error < 1e-3);
    assert!((base_res.height - 1.75).abs() < 1e-3);
    assert!(!base_res.role_faces["torso"].is_empty());
    assert!(!base_res.role_faces["pelvis"].is_empty());
    assert!(!base_res.sockets.is_empty());

    // 3. Auto-rig + procedural clips + facial morph + ragdoll fit + posed preview deformation.
    hero = hero.auto_rig_preset(RigPreset::Biped, None, AutoSkinOptions::default())?;
    hero.add_procedural_clip(AnimationPreset::IdleBreathe, 2.0, 0.80, None)?
        .add_procedural_clip(AnimationPreset::WalkCycle, 1.2, 0.65, None)?
        .add_procedural_morph_target(MorphPreset::Smile, "smile", 0.75)?;
    let ragdoll = hero.fit_ragdoll(RagdollOptions::default())?;
    assert_eq!(ragdoll.capsules.len(), 13);

    let deformed = hero.deform_for_preview(
        Some("walk_cycle"),
        Some(0.3),
        &BTreeMap::from([("smile".to_owned(), 1.0_f32)]),
    )?;
    assert_eq!(deformed.vertices.len(), hero.mesh().vertices.len());
    let moved = deformed
        .vertices
        .values()
        .zip(hero.mesh().vertices.values())
        .filter(|(a, b)| {
            let d = (a[0] - b[0]).abs() + (a[1] - b[1]).abs() + (a[2] - b[2]).abs();
            d > 1e-4
        })
        .count();
    assert!(
        moved > 50,
        "expected posed/morphed preview mesh to displace vertices, got moved={moved}"
    );

    // 4. Zero-poke-through garment shell extraction from torso+pelvis roles + weight transfer.
    let mut tunic_faces = Vec::new();
    tunic_faces.extend_from_slice(&base_res.role_faces["torso"]);
    tunic_faces.extend_from_slice(&base_res.role_faces["pelvis"]);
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

    // 5. Extended MOLDPAK1 pack (flags == MOLDPAK_FLAG_INDEXED | MOLDPAK_FLAG_EXTENDED_SKIN == 3)
    //    preserving ragdoll capsules & attachment sockets with O(1) lazy asset load.
    let skinned = hero.to_skinned_engine_asset("phase31_hero")?;
    let pack_sockets = vec![
        PackSocket {
            name: "head_crown".into(),
            bone_index: 4,
            bone_name: "head".into(),
            local_translation: [0.0, 0.0, 0.14],
            local_rotation_quat: [0.0, 0.0, 0.0, 1.0],
        },
        PackSocket {
            name: "hand_r_grip".into(),
            bone_index: 8,
            bone_name: "forearm_r".into(),
            local_translation: [0.08, 0.0, -0.04],
            local_rotation_quat: [0.0, 0.0, 0.0, 1.0],
        },
    ];
    let mut builder = MoldPackBuilder::new();
    builder.add_skinned_asset_extended(&skinned, Some(&ragdoll), &pack_sockets);

    let tmp_path = std::env::temp_dir().join(format!(
        "mold_phase31_extended_{}.moldpack",
        std::process::id()
    ));
    let written = builder.write_file(&tmp_path)?;
    assert!(written > MOLDPAK_HEADER_BYTES);

    let idx = inspect_moldpack_index(&tmp_path)?;
    assert_eq!(
        idx.header.flags,
        MOLDPAK_FLAG_INDEXED | MOLDPAK_FLAG_EXTENDED_SKIN
    );
    assert_eq!(idx.header.flags, 3);
    assert_eq!(idx.assets.len(), 1);

    let lazy = load_moldpack_asset(&tmp_path, "phase31_hero")?;
    let full = read_moldpack(&tmp_path)?;
    let _ = std::fs::remove_file(&tmp_path);

    assert_eq!(&lazy, &full.assets[0]);
    let loaded_skin = lazy.skin.as_ref().expect("extended skin in loaded asset");
    assert_eq!(loaded_skin.bones.len(), 13);
    assert_eq!(loaded_skin.morph_targets.len(), 1);
    assert_eq!(loaded_skin.clips.len(), 2);
    assert_eq!(loaded_skin.ragdoll_capsules.len(), 13);
    assert_eq!(loaded_skin.sockets, pack_sockets);

    Ok(())
}

#[test]
fn phase32_character_pbr_paint_22bone_hero_rig_and_zero_alloc_runtime_animator() -> mold::Result<()>
{
    fn mat4_pos(m: &[f32; 16]) -> [f32; 3] {
        [m[12], m[13], m[14]]
    }
    fn dist3(a: [f32; 3], b: [f32; 3]) -> f32 {
        let dx = f64::from(a[0] - b[0]);
        let dy = f64::from(a[1] - b[1]);
        let dz = f64::from(a[2] - b[2]);
        (dx * dx + dy * dy + dz * dz).sqrt() as f32
    }
    fn bone_rest_world(bones: &[EngineBone], index: usize) -> [f32; 3] {
        let mut p = [0.0_f64; 3];
        let mut cur = Some(index);
        while let Some(i) = cur {
            let b = &bones[i];
            p[0] += f64::from(b.rest_translation[0]);
            p[1] += f64::from(b.rest_translation[1]);
            p[2] += f64::from(b.rest_translation[2]);
            cur = b.parent.map(|parent| parent as usize);
        }
        [p[0] as f32, p[1] as f32, p[2] as f32]
    }

    // 1. Heroic A-pose character base -> FrontierRanger multi-zone 4-PNG PBR paint.
    let (mut hero, base_res) = Model::character_base(CharacterBaseOptions {
        archetype: CharacterArchetype::Heroic,
        pose: CharacterPose::APose,
        resolution: 22,
        ..CharacterBaseOptions::default()
    })?;
    let paint = hero.synthesize_character_pbr(&CharacterPaintSpec {
        preset: CharacterPaintPreset::FrontierRanger,
        material_name: "frontier_ranger".into(),
        resolution: 128,
        seed: 32,
        ..CharacterPaintSpec::default()
    })?;
    assert_eq!(paint.embedded_textures.len(), 4);
    assert_eq!(hero.embedded_textures().len(), 4);
    assert!(paint.zones_painted >= 3);
    assert!(paint.facial_features_painted);
    assert!(paint.coverage_ratio > 0.1);
    for png in hero.embedded_textures().values() {
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
    }

    // 2. 22-bone HeroBiped rig + non-invalidating post-rig auto_smooth + clips + facial morphs
    //    + 22-capsule ragdoll fit.
    let mut hero = hero.auto_rig_preset(RigPreset::HeroBiped, None, AutoSkinOptions::default())?;
    assert_eq!(hero.skin_definition().expect("hero skin").bones.len(), 22);

    hero = hero.auto_smooth(35.0)?;
    assert_eq!(
        hero.skin_definition()
            .expect("skin must survive post-rig auto_smooth")
            .bones
            .len(),
        22
    );
    // Re-paint after auto_smooth (since auto_smooth clears stale embedded textures) and confirm rig survives.
    let paint_post_rig = hero.synthesize_character_pbr(&CharacterPaintSpec {
        preset: CharacterPaintPreset::FrontierRanger,
        material_name: "frontier_ranger".into(),
        resolution: 128,
        seed: 32,
        ..CharacterPaintSpec::default()
    })?;
    assert_eq!(paint_post_rig.embedded_textures.len(), 4);
    assert_eq!(
        hero.skin_definition()
            .expect("skin must survive post-rig synthesize_character_pbr")
            .bones
            .len(),
        22
    );

    hero.add_procedural_clip(AnimationPreset::IdleBreathe, 2.0, 0.80, None)?
        .add_procedural_clip(AnimationPreset::WalkCycle, 1.2, 0.65, None)?
        .add_procedural_morph_target(MorphPreset::Smile, "smile", 0.75)?
        .add_procedural_morph_target(MorphPreset::Snarl, "snarl", 0.65)?
        .add_procedural_morph_target(MorphPreset::Shock, "shock", 0.65)?;

    let ragdoll = hero.fit_ragdoll(RagdollOptions::default())?;
    assert_eq!(ragdoll.capsules.len(), 22);
    assert!(ragdoll.total_mass_kg.is_finite() && ragdoll.total_mass_kg > 0.0);

    // 3. Extended indexed MOLDPAK1 (`flags == 3`) with 22 bones, 22 ragdoll capsules, 6 sockets,
    //    3 morphs, 2 clips, and 4 embedded PBR PNGs.
    let skinned = hero.to_skinned_engine_asset("phase32_hero")?;
    assert_eq!(skinned.bones.len(), 22);
    assert_eq!(skinned.morph_targets.len(), 3);
    assert_eq!(skinned.clips.len(), 2);
    assert_eq!(skinned.asset.embedded_textures.len(), 4);

    let pack_sockets: Vec<PackSocket> = base_res
        .sockets
        .iter()
        .map(|s| {
            let bone_index = skinned
                .bones
                .iter()
                .position(|b| b.name == s.bone_name)
                .unwrap_or(0);
            let bw = bone_rest_world(&skinned.bones, bone_index);
            PackSocket {
                name: s.name.clone(),
                bone_index: bone_index as u32,
                bone_name: skinned.bones[bone_index].name.clone(),
                local_translation: [
                    s.position[0] as f32 - bw[0],
                    s.position[1] as f32 - bw[1],
                    s.position[2] as f32 - bw[2],
                ],
                local_rotation_quat: s.rotation_quat,
            }
        })
        .collect();
    assert_eq!(pack_sockets.len(), 7);
    assert!(pack_sockets.iter().any(|s| s.name == "weapon_hand_r"));

    let mut builder = MoldPackBuilder::new();
    builder.add_skinned_asset_extended(&skinned, Some(&ragdoll), &pack_sockets);
    let pack_bytes = builder.to_bytes_indexed()?;
    let idx = MoldPack::inspect_index(&pack_bytes)?;
    assert_eq!(
        idx.header.flags,
        MOLDPAK_FLAG_INDEXED | MOLDPAK_FLAG_EXTENDED_SKIN
    );
    assert_eq!(idx.header.flags, 3);

    // 4. Stream straight into zero-alloc CharacterAnimator via `animator_from_moldpack_asset`
    //    and `animator_from_moldpack_file`.
    let tmp_path = std::env::temp_dir().join(format!(
        "mold_phase32_runtime_{}.moldpack",
        std::process::id()
    ));
    std::fs::write(&tmp_path, &pack_bytes)?;
    let anim_from_file = animator_from_moldpack_file(&tmp_path, "phase32_hero")?;
    let _ = std::fs::remove_file(&tmp_path);
    assert_eq!(anim_from_file.skin_matrices().len(), 22);

    let mut anim = animator_from_moldpack_asset(&pack_bytes, "phase32_hero")?;
    assert_eq!(anim.skin_matrices().len(), 22);
    assert_eq!(anim.morph_weights().len(), 3);
    assert_eq!(anim.ragdoll_world_capsules().len(), 22);
    let rest_grip = anim
        .socket_world_matrix("hand_r_grip")
        .expect("hand_r_grip socket");

    anim.play_clip("idle_breathe", true)?;
    anim.set_morph_weight("smile", 0.65)?;
    anim.tick(0.20);
    anim.crossfade_to("walk_cycle", 0.35, true)?;
    assert!(anim.is_crossfading());
    anim.tick(0.15);
    assert!(anim.is_crossfading());
    anim.tick(0.25);
    assert!(!anim.is_crossfading());
    assert_eq!(anim.active_clip(), Some("walk_cycle"));
    assert!((anim.morph_weights()[0] - 0.65).abs() < 1e-6);

    // 2-bone foot IK on left leg chain (`leg_l -> shin_l -> foot_l`).
    let leg_pos = mat4_pos(&anim.bone_world_matrix("leg_l").unwrap());
    let shin_pos = mat4_pos(&anim.bone_world_matrix("shin_l").unwrap());
    let foot_pos = mat4_pos(&anim.bone_world_matrix("foot_l").unwrap());
    let max_reach = (dist3(leg_pos, shin_pos) + dist3(shin_pos, foot_pos)) * 0.90;
    let target = [leg_pos[0], leg_pos[1] + 0.14, leg_pos[2] - 0.85 * max_reach];
    let ik = anim.apply_two_bone_ik("leg_l", "shin_l", "foot_l", target, [0.0, 1.0, 0.0])?;
    assert!(!ik.clamped, "foot IK target must be reachable");
    assert!(
        ik.reach_error < 1e-3,
        "expected IK reach_error < 1e-3, got {}",
        ik.reach_error
    );
    let foot_after = mat4_pos(&anim.bone_world_matrix("foot_l").unwrap());
    assert!(dist3(foot_after, target) < 1e-3);

    // Socket world matrix & 22 synchronized world ragdoll capsules.
    let posed_grip = anim
        .socket_world_matrix("hand_r_grip")
        .expect("hand_r_grip socket after animation");
    assert!(posed_grip.iter().all(|v| v.is_finite()));
    assert!(
        dist3(mat4_pos(&rest_grip), mat4_pos(&posed_grip)) > 1e-3,
        "hand_r_grip must move with animated hand_r"
    );
    let world_caps = anim.ragdoll_world_capsules();
    assert_eq!(world_caps.len(), 22);
    assert!(world_caps.iter().all(|c| {
        c.start.iter().all(|v| v.is_finite())
            && c.end.iter().all(|v| v.is_finite())
            && c.radius > 0.0
            && c.mass_kg > 0.0
    }));

    // 5. Quadruped + CharacterPaintPreset::TimberWolf PBR synthesis & 1-draw-call GLB check.
    let (mut wolf, _wolf_base) = Model::character_base(CharacterBaseOptions {
        resolution: 20,
        ..CharacterBaseOptions::for_archetype(CharacterArchetype::Quadruped)
    })?;
    let wolf_paint = wolf.synthesize_character_pbr(&CharacterPaintSpec {
        preset: CharacterPaintPreset::TimberWolf,
        material_name: "timber_wolf".into(),
        resolution: 128,
        seed: 77,
        ..CharacterPaintSpec::default()
    })?;
    assert_eq!(wolf_paint.embedded_textures.len(), 4);
    assert_eq!(wolf.embedded_textures().len(), 4);
    assert!(wolf_paint.coverage_ratio > 0.1);
    let wolf_glb = wolf.to_glb_bytes("timber_wolf")?;
    let wolf_check = mesh_model::export_checks::check_glb_bytes(&wolf_glb)
        .expect("check_glb_bytes must parse TimberWolf GLB");
    assert_eq!(wolf_check["ok"], serde_json::json!(true), "{wolf_check}");
    let wolf_json_len = u32::from_le_bytes(wolf_glb[12..16].try_into().unwrap()) as usize;
    let wolf_doc: serde_json::Value =
        serde_json::from_slice(&wolf_glb[20..20 + wolf_json_len]).expect("wolf GLB JSON");
    assert_eq!(wolf_doc["materials"].as_array().map(Vec::len), Some(1));
    assert_eq!(wolf_doc["images"].as_array().map(Vec::len), Some(4));

    Ok(())
}

#[test]
fn phase33_quad_retopo_composed_2dc_hero_spring_bones_and_world_streamer() -> mold::Result<()> {
    fn mat4_pos(m: &[f32; 16]) -> [f32; 3] {
        [m[12], m[13], m[14]]
    }
    fn dist3(a: [f32; 3], b: [f32; 3]) -> f32 {
        let dx = f64::from(a[0] - b[0]);
        let dy = f64::from(a[1] - b[1]);
        let dz = f64::from(a[2] - b[2]);
        (dx * dx + dy * dy + dz * dz).sqrt() as f32
    }
    fn bone_rest_world(bones: &[EngineBone], index: usize) -> [f32; 3] {
        let mut p = [0.0_f64; 3];
        let mut cur = Some(index);
        while let Some(i) = cur {
            let b = &bones[i];
            p[0] += f64::from(b.rest_translation[0]);
            p[1] += f64::from(b.rest_translation[1]);
            p[2] += f64::from(b.rest_translation[2]);
            cur = b.parent.map(|parent| parent as usize);
        }
        [p[0] as f32, p[1] as f32, p[2] as f32]
    }

    // 1. Heroic A-pose base -> FrontierRanger PBR -> 22-bone HeroBiped -> WalkCycle clip
    //    -> Model::quad_retopo verifying quad_ratio > 0.35, symmetry preserved, and skin
    //    weights cleanly re-transferred.
    let (mut hero, base_res) = Model::character_base(CharacterBaseOptions {
        archetype: CharacterArchetype::Heroic,
        pose: CharacterPose::APose,
        resolution: 22,
        ..CharacterBaseOptions::default()
    })?;
    let paint = hero.synthesize_character_pbr(&CharacterPaintSpec {
        preset: CharacterPaintPreset::FrontierRanger,
        material_name: "frontier_ranger".into(),
        resolution: 128,
        seed: 33,
        ..CharacterPaintSpec::default()
    })?;
    assert_eq!(paint.embedded_textures.len(), 4);

    let mut hero = hero.auto_rig_preset(RigPreset::HeroBiped, None, AutoSkinOptions::default())?;
    hero.add_procedural_clip(AnimationPreset::WalkCycle, 1.2, 0.65, None)?;

    // Extract tunic BEFORE quad_retopo (since role_faces reference base FaceIds).
    let mut tunic_faces = Vec::new();
    tunic_faces.extend_from_slice(&base_res.role_faces["torso"]);
    tunic_faces.extend_from_slice(&base_res.role_faces["pelvis"]);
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
    let tunic_xfer = tunic.transfer_skin_weights_from(&hero, WeightTransferOptions::default())?;
    assert_eq!(tunic_xfer.transferred_vertices, tunic.mesh().vertices.len());

    // Retopologize the rigged hero into a quad-dominant organic mesh.
    let retopo = hero.quad_retopo(&QuadRetopoOptions::default())?;
    assert!(
        retopo.quad_ratio > 0.35,
        "expected quad_ratio > 0.35, got {:.3} (quads={}, tris={})",
        retopo.quad_ratio,
        retopo.quad_count,
        retopo.triangle_count
    );
    assert!(retopo.quad_count > 0);
    assert!(retopo.mean_quad_quality > 0.5);
    assert_eq!(hero.embedded_textures().len(), 4);

    let retopo_skin = hero
        .skin_definition()
        .expect("quad_retopo must re-transfer active skin weights");
    assert_eq!(retopo_skin.bones.len(), 22);
    assert_eq!(retopo_skin.weights.len(), hero.mesh().vertices.len());
    assert_eq!(retopo_skin.clips.len(), 1);

    let audit = hero.audit_character(None, CharacterAuditOptions::default())?;
    assert!(audit.watertight, "quad-retopo hero must remain watertight");
    assert!(audit.has_skin);
    assert_eq!(audit.bone_count, 22);
    assert!(
        audit.max_weight_sum_error < 1e-4,
        "re-transferred skin weights must be normalized, got {}",
        audit.max_weight_sum_error
    );
    assert!(
        audit.symmetry_max_error < 2e-2,
        "quad_retopo must preserve X-symmetry, got max_err={}",
        audit.symmetry_max_error
    );

    // 2. Bake spring-bone secondary motion into a validated clip via `bake_spring_chain_to_clip`.
    let spring_cfg = SpringChainConfig {
        name: "arm_l_spring".into(),
        bone_names: vec!["arm_l".into(), "forearm_l".into(), "hand_l".into()],
        stiffness: 16.0,
        damping: 0.20,
        gravity: [0.0, 0.0, -9.81],
        wind: [5.0, 2.0, 0.0],
        max_angle_rad: 0.60,
    };
    let walk_clip = retopo_skin.clips[0].clone();
    let baked_spring_clip = bake_spring_chain_to_clip(retopo_skin, &walk_clip, &spring_cfg, 2)?;
    assert_eq!(baked_spring_clip.name, walk_clip.name);
    assert_eq!(baked_spring_clip.keys.len(), walk_clip.keys.len());

    // Add a second clip (IdleBreathe) and facial morph onto hero so composed hero has 2 clips + 1 morph.
    hero.add_procedural_clip(AnimationPreset::IdleBreathe, 2.0, 0.80, None)?
        .add_procedural_morph_target(MorphPreset::Smile, "smile", 0.75)?;
    let mut hero_skin = hero.skin_definition().expect("hero skin").clone();
    hero_skin.clips[0] = baked_spring_clip;

    // 3. Build helmet + AlphaCards hair and compose 4 parts via `compose_skinned_character`.
    let (hero_lo, hero_hi) = hero.bounds().expect("hero bounds");
    let head_z = hero_lo[2] + 0.915 * (hero_hi[2] - hero_lo[2]);
    let helmet = Model::box_solid([0.26, 0.26, 0.20])?
        .chamfer_outer_caps(0.03)?
        .translate([0.0, 0.0, head_z + 0.05])?
        .assign_material_all(
            "steel_helm",
            PbrMaterial::new("steel_helm", [0.58, 0.60, 0.64, 1.0])
                .metallic(0.85)
                .roughness(0.30),
        )?;
    let hair = Model::character_hair(
        HairOptions {
            style: HairStyle::SweptBack,
            geometry_mode: HairGeometryMode::AlphaCards,
            head_center: [0.0, 0.0, head_z],
            head_radius: 0.115,
            strand_count: 14,
            texture_resolution: 64,
            seed: 33,
            ..HairOptions::default()
        },
        Some(&hero),
    )?;
    assert_eq!(hair.embedded_textures().len(), 1);

    let hero_skinned_ref = hero.to_skinned_engine_asset("ref_hero")?;
    let pack_sockets: Vec<PackSocket> = base_res
        .sockets
        .iter()
        .map(|s| {
            let bone_index = hero_skinned_ref
                .bones
                .iter()
                .position(|b| b.name == s.bone_name)
                .unwrap_or(0);
            let bw = bone_rest_world(&hero_skinned_ref.bones, bone_index);
            PackSocket {
                name: s.name.clone(),
                bone_index: bone_index as u32,
                bone_name: hero_skinned_ref.bones[bone_index].name.clone(),
                local_translation: [
                    s.position[0] as f32 - bw[0],
                    s.position[1] as f32 - bw[1],
                    s.position[2] as f32 - bw[2],
                ],
                local_rotation_quat: s.rotation_quat,
            }
        })
        .collect();

    let body_part = CharacterPartInput {
        name: "body".into(),
        mesh: hero.mesh().clone(),
        skin: Some(hero_skin),
        rigid_bone_name: None,
        materials: hero.materials().clone(),
        embedded_textures: hero.embedded_textures().clone(),
        allow_self_intersections: false,
    };
    let attachments = vec![
        CharacterPartInput {
            name: "tunic".into(),
            mesh: tunic.mesh().clone(),
            skin: Some(tunic.skin_definition().expect("tunic skin").clone()),
            rigid_bone_name: None,
            materials: tunic.materials().clone(),
            embedded_textures: tunic.embedded_textures().clone(),
            allow_self_intersections: false,
        },
        CharacterPartInput {
            name: "helmet".into(),
            mesh: helmet.mesh().clone(),
            skin: None,
            rigid_bone_name: Some("head".into()),
            materials: helmet.materials().clone(),
            embedded_textures: helmet.embedded_textures().clone(),
            allow_self_intersections: false,
        },
        CharacterPartInput {
            name: "hair".into(),
            mesh: hair.mesh().clone(),
            skin: None,
            rigid_bone_name: Some("head".into()),
            materials: hair.materials().clone(),
            embedded_textures: hair.embedded_textures().clone(),
            allow_self_intersections: true,
        },
    ];

    let composed = compose_skinned_character(
        &body_part,
        &attachments,
        &ComposeCharacterOptions {
            name: "dressed_ranger_p33".into(),
            atlas_opaque_materials: true,
            atlas_resolution: 256,
            include_ragdoll: true,
            sockets: pack_sockets,
        },
    )?;
    assert_eq!(composed.part_count, 4);
    assert_eq!(composed.draw_calls, 2);
    assert_eq!(composed.opaque_slots, 1);
    assert_eq!(composed.alpha_mask_slots, 1);
    assert_eq!(&composed.glb_bytes[0..4], b"glTF");

    // Verify glTF 2.0 structure of composed GLB.
    let glb_json_len = u32::from_le_bytes(composed.glb_bytes[12..16].try_into().unwrap()) as usize;
    let glb_doc: serde_json::Value =
        serde_json::from_slice(&composed.glb_bytes[20..20 + glb_json_len])
            .expect("composed GLB JSON");
    assert_eq!(glb_doc["asset"]["version"], serde_json::json!("2.0"));
    assert_eq!(
        glb_doc["skins"][0]["joints"].as_array().map(Vec::len),
        Some(22)
    );
    assert_eq!(glb_doc["materials"].as_array().map(Vec::len), Some(2));
    assert_eq!(glb_doc["animations"].as_array().map(Vec::len), Some(2));
    assert_eq!(
        glb_doc["materials"][0]["alphaMode"],
        serde_json::json!("OPAQUE")
    );
    assert_eq!(
        glb_doc["materials"][1]["alphaMode"],
        serde_json::json!("MASK")
    );

    // 4. Pack 2x2 tiled terrain (with 2 LODs) + composed 2dc hero into indexed MOLDPAK1 (flags==3).
    let terrain = build_tiled_terrain(&TiledTerrainOptions {
        tiles_x: 2,
        tiles_y: 2,
        tile_size: 8.0,
        subdivisions_per_tile: 8,
        height_scale: 1.4,
        seed: 33,
        origin: [0.0, 0.0, 0.0],
        carve_kind: Some(CarveKind::River),
        path_points: vec![[-7.0, -2.0], [0.0, 0.5], [7.0, 2.0]],
        path_width: 2.0,
        path_depth: 0.8,
        path_bank_slope: 0.75,
        vertex_color_mode: Some(VertexColorMode::TerrainSplat),
        material_preset: MaterialPreset::WeatheredStone,
        top_coat: Some(TopCoatKind::Moss),
        texture_resolution: 64,
        lod_ratios: vec![0.5, 0.25],
        build_colliders: true,
        scene_name: "p33_terrain".into(),
    })?;

    let mut pack_builder = MoldPackBuilder::new();
    pack_builder
        .add_pack(&terrain.pack)
        .add_pack_asset(composed.pack_asset.clone());
    let pack_bytes = pack_builder.to_bytes_indexed()?;
    let idx = MoldPack::inspect_index(&pack_bytes)?;
    assert_eq!(
        idx.header.flags,
        MOLDPAK_FLAG_INDEXED | MOLDPAK_FLAG_EXTENDED_SKIN
    );
    assert_eq!(idx.header.flags, 3);

    // Also exercise `world_streamer_from_moldpack_file`.
    let tmp_path = std::env::temp_dir().join(format!(
        "mold_phase33_world_{}.moldpack",
        std::process::id()
    ));
    std::fs::write(&tmp_path, &pack_bytes)?;
    let streamer_from_file = world_streamer_from_moldpack_file(&tmp_path)?;
    let _ = std::fs::remove_file(&tmp_path);
    assert_eq!(streamer_from_file.index().assets.len(), 5);

    // 5. WorldStreamer: lazy camera streaming, select_lod, and < 2 µs terrain height sampling
    //    feeding CharacterAnimator::apply_two_bone_ik + live CharacterAnimator::add_spring_chain.
    let mut streamer = WorldStreamer::from_moldpack_bytes(pack_bytes)?;
    assert!(streamer.loaded_asset_names().is_empty());

    let delta = streamer.update_camera([0.0, 0.0, 1.5], 20.0, 40.0)?;
    assert_eq!(delta.loaded.len(), 5);
    assert!(delta.unloaded.is_empty());
    assert_eq!(delta.active_asset_count, 5);

    assert_eq!(streamer.select_lod("tile_0_0", 5.0, &[12.0, 30.0]), Some(0));
    assert_eq!(
        streamer.select_lod("tile_0_0", 18.0, &[12.0, 30.0]),
        Some(1)
    );
    assert_eq!(
        streamer.select_lod("tile_0_0", 45.0, &[12.0, 30.0]),
        Some(2)
    );

    let queries = 1_000usize;
    let t_start = std::time::Instant::now();
    let mut height_acc = 0.0_f64;
    for i in 0..queries {
        let x = -6.5 + 13.0 * ((i % 32) as f32 / 31.0);
        let y = -6.5 + 13.0 * ((i / 32) as f32 / 31.0);
        let sample = streamer
            .sample_terrain_height(x, y)
            .expect("terrain height must hit 2x2 grid");
        assert!(sample.height.is_finite());
        assert!(sample.normal[2] > 0.1);
        height_acc += f64::from(sample.height);
    }
    let us_per_sample = (t_start.elapsed().as_secs_f64() * 1_000_000.0) / (queries as f64);
    assert!(height_acc.is_finite());
    assert!(us_per_sample.is_finite() && us_per_sample >= 0.0);
    #[cfg(not(debug_assertions))]
    assert!(
        us_per_sample < 2.0,
        "expected sample_terrain_height < 2.0 us/sample in release, got {us_per_sample:.3} us/sample"
    );

    // Live spring chain + terrain-sampled 2-bone foot IK on the streamed composed 2dc hero.
    let streamed_skin = streamer
        .loaded_asset("dressed_ranger_p33")
        .expect("dressed_ranger_p33 loaded")
        .skin
        .clone()
        .expect("dressed_ranger_p33 skin");
    let mut anim = CharacterAnimator::from_pack_skin(streamed_skin)?;
    anim.add_spring_chain(SpringChainConfig {
        name: "live_arm_l".into(),
        bone_names: vec!["arm_l".into(), "forearm_l".into(), "hand_l".into()],
        stiffness: 18.0,
        damping: 0.20,
        gravity: [0.0, 0.0, -9.81],
        wind: [4.0, 1.5, 0.0],
        max_angle_rad: 0.55,
    })?;
    assert_eq!(anim.spring_chain_count(), 1);
    anim.play_clip("walk_cycle", true)?;
    anim.set_morph_weight("smile", 0.5)?;
    let hand_before = mat4_pos(&anim.bone_world_matrix("hand_l").unwrap());
    for _ in 0..30 {
        anim.tick(1.0 / 60.0);
    }
    let hand_after = mat4_pos(&anim.bone_world_matrix("hand_l").unwrap());
    assert!(
        dist3(hand_before, hand_after) > 1e-4,
        "live spring chain + clip must move hand_l"
    );

    // Feed sampled terrain height directly into `apply_two_bone_ik`.
    let ground_center = streamer
        .sample_terrain_height(1.0, 1.0)
        .expect("center sample")
        .height;
    let foot_ground = streamer
        .sample_terrain_height(1.0, 1.12)
        .expect("foot sample")
        .height;
    let leg_pos = mat4_pos(&anim.bone_world_matrix("leg_l").unwrap());
    let shin_pos = mat4_pos(&anim.bone_world_matrix("shin_l").unwrap());
    let foot_pos = mat4_pos(&anim.bone_world_matrix("foot_l").unwrap());
    let max_reach = (dist3(leg_pos, shin_pos) + dist3(shin_pos, foot_pos)) * 0.92;
    let target_z = (foot_pos[2] + (foot_ground - ground_center).clamp(-0.12, 0.12))
        .clamp(leg_pos[2] - 0.88 * max_reach, leg_pos[2] - 0.35 * max_reach);
    let target = [leg_pos[0], leg_pos[1] + 0.12, target_z];
    let ik = anim.apply_two_bone_ik("leg_l", "shin_l", "foot_l", target, [0.0, 1.0, 0.0])?;
    assert!(!ik.clamped, "terrain foot IK target must be reachable");
    assert!(
        ik.reach_error < 1e-3,
        "expected IK reach_error < 1e-3, got {}",
        ik.reach_error
    );

    // Evict far camera to confirm WorldStreamer hysteresis eviction.
    let evict = streamer.update_camera([500.0, 500.0, 0.0], 20.0, 40.0)?;
    assert_eq!(evict.unloaded.len(), 5);
    assert_eq!(evict.active_asset_count, 0);
    assert!(streamer.sample_terrain_height(0.0, 0.0).is_none());

    Ok(())
}

#[test]
fn phase34_motion_library_retarget_blendspace2d_overlay_and_look_at() -> Result<()> {
    fn mat4_pos(m: &[f32; 16]) -> [f32; 3] {
        [m[12], m[13], m[14]]
    }
    fn mat4_col1(m: &[f32; 16]) -> [f32; 3] {
        // Column 1 is the transformed local +Y (forward) axis.
        [m[4], m[5], m[6]]
    }
    fn dist3(a: [f32; 3], b: [f32; 3]) -> f32 {
        let dx = f64::from(a[0] - b[0]);
        let dy = f64::from(a[1] - b[1]);
        let dz = f64::from(a[2] - b[2]);
        (dx * dx + dy * dy + dz * dz).sqrt() as f32
    }
    fn dot3(a: [f32; 3], b: [f32; 3]) -> f32 {
        a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
    }
    fn normalize3(v: [f32; 3]) -> [f32; 3] {
        let len = dot3(v, v).sqrt().max(1e-8);
        [v[0] / len, v[1] / len, v[2] / len]
    }

    // 1. Build 1.80 m Heroic 22-bone HeroBiped character and validate all 8 new Phase 34
    //    AnimationPresets (plus IdleBreathe & WalkCycle for the BlendSpace2D).
    let (hero_base, _) = Model::character_base(CharacterBaseOptions {
        archetype: CharacterArchetype::Heroic,
        pose: CharacterPose::APose,
        height: 1.80,
        resolution: 22,
        ..CharacterBaseOptions::default()
    })?;
    let mut hero =
        hero_base.auto_rig_preset(RigPreset::HeroBiped, None, AutoSkinOptions::default())?;

    hero.add_procedural_clip(AnimationPreset::IdleBreathe, 2.0, 0.80, None)?
        .add_procedural_clip(AnimationPreset::WalkCycle, 1.2, 0.65, None)?;

    let new_presets = [
        (AnimationPreset::RunCycle, "run_cycle", 0.75_f32, true),
        (AnimationPreset::JumpLand, "jump_land", 1.0, true),
        (AnimationPreset::CrouchIdle, "crouch_idle", 1.8, true),
        (AnimationPreset::DodgeRoll, "dodge_roll", 0.9, true),
        (AnimationPreset::SwordSlash, "sword_slash", 0.85, true),
        (AnimationPreset::BowDraw, "bow_draw", 1.1, true),
        (AnimationPreset::HitReact, "hit_react", 0.65, true),
        (AnimationPreset::DeathCollapse, "death_collapse", 1.2, false),
    ];
    for &(preset, expected_name, duration, is_looping) in &new_presets {
        hero.add_procedural_clip(preset, duration, 0.85, None)?;
        let clip = hero
            .skin_definition()
            .expect("hero skin")
            .clips
            .iter()
            .find(|c| c.name == expected_name)
            .unwrap_or_else(|| panic!("missing generated clip '{expected_name}'"));
        assert!(clip.keys.len() >= 2);
        if is_looping {
            assert_eq!(
                clip.keys.first().unwrap().pose,
                clip.keys.last().unwrap().pose,
                "cyclic preset '{expected_name}' must loop seamlessly"
            );
        } else {
            assert_ne!(
                clip.keys.first().unwrap().pose,
                clip.keys.last().unwrap().pose,
                "one-shot preset '{expected_name}' must end in a terminal pose"
            );
        }
    }
    let hero_skin = hero.skin_definition().expect("hero skin").clone();
    assert_eq!(hero_skin.bones.len(), 22);
    assert_eq!(hero_skin.clips.len(), 10);

    // 2. Cross-proportion retargeting: Heroic (1.80 m, 22-bone) -> Stout (1.40 m, 22-bone).
    let (stout_base, _) = Model::character_base(CharacterBaseOptions {
        archetype: CharacterArchetype::Stout,
        pose: CharacterPose::APose,
        height: 1.40,
        resolution: 22,
        ..CharacterBaseOptions::for_archetype(CharacterArchetype::Stout)
    })?;
    let stout_22 =
        stout_base.auto_rig_preset(RigPreset::HeroBiped, None, AutoSkinOptions::default())?;
    let stout_22_skin = stout_22.skin_definition().expect("stout 22 skin");

    for clip_name in ["run_cycle", "sword_slash", "jump_land", "death_collapse"] {
        let src_clip = hero_skin
            .clips
            .iter()
            .find(|c| c.name == clip_name)
            .expect("source clip");
        let (retargeted, report) = retarget_clip(
            &hero_skin.bones,
            stout_22_skin,
            src_clip,
            &RetargetOptions::default(),
        )?;
        assert_eq!(report.clip_name, clip_name);
        assert_eq!(report.matched_bones, 22);
        assert!(report.skipped_source_bones.is_empty());
        assert!(
            report.root_height_scale > 0.60 && report.root_height_scale < 0.85,
            "expected Stout/Heroic root_height_scale in (0.60, 0.85), got {}",
            report.root_height_scale
        );
        assert_eq!(report.keyframes, src_clip.keys.len());
        let mut stout_with_clip = stout_22_skin.clone();
        stout_with_clip.clips.push(retargeted.clone());
        mesh_model::character_skin::validate(
            stout_22.mesh(),
            stout_22.revision(),
            &stout_with_clip,
        )?;
        let reports = mesh_model::character_skin::validate_clip_poses(
            stout_22.mesh(),
            stout_22.revision(),
            stout_22_skin,
            &retargeted,
        )?;
        assert!(
            reports.iter().all(|r| {
                r.collapsed_triangles.is_empty() && r.undefined_orientation_triangles.is_empty()
            }),
            "retargeted 22-bone clip '{clip_name}' must deform without collapsed/degenerate triangles on Stout target"
        );
    }

    // 3. Cross-tier retargeting: Heroic (22-bone HeroBiped) -> Stout (13-bone Biped).
    let (stout_13_base, _) = Model::character_base(CharacterBaseOptions {
        archetype: CharacterArchetype::Stout,
        pose: CharacterPose::APose,
        height: 1.40,
        resolution: 22,
        ..CharacterBaseOptions::for_archetype(CharacterArchetype::Stout)
    })?;
    let stout_13 =
        stout_13_base.auto_rig_preset(RigPreset::Biped, None, AutoSkinOptions::default())?;
    let stout_13_skin = stout_13.skin_definition().expect("stout 13 skin");
    assert_eq!(stout_13_skin.bones.len(), 13);

    let run_src = hero_skin
        .clips
        .iter()
        .find(|c| c.name == "run_cycle")
        .expect("run_cycle");
    let (retargeted_13, report_13) = retarget_clip(
        &hero_skin.bones,
        stout_13_skin,
        run_src,
        &RetargetOptions {
            output_clip_name: Some("stout_run_13".to_owned()),
            ..RetargetOptions::default()
        },
    )?;
    assert_eq!(retargeted_13.name, "stout_run_13");
    assert_eq!(report_13.matched_bones, 13);
    assert_eq!(report_13.skipped_source_bones.len(), 9);
    assert!(report_13.root_height_scale < 0.85);
    let mut stout_13_with_clip = stout_13_skin.clone();
    stout_13_with_clip.clips.push(retargeted_13.clone());
    mesh_model::character_skin::validate(
        stout_13.mesh(),
        stout_13.revision(),
        &stout_13_with_clip,
    )?;
    let reports_13 = mesh_model::character_skin::validate_clip_poses(
        stout_13.mesh(),
        stout_13.revision(),
        stout_13_skin,
        &retargeted_13,
    )?;
    assert!(reports_13.iter().all(|r| {
        r.collapsed_triangles.is_empty() && r.undefined_orientation_triangles.is_empty()
    }));

    // 4. Pack 22-bone hero into indexed MOLDPAK1 and verify CharacterAnimator BlendSpace2D,
    //    masked upper-body overlay, and 4-bone apply_look_at (neck, head, eye_l, eye_r).
    let hero_ragdoll = hero.fit_ragdoll(RagdollOptions::default())?;
    let hero_skinned = hero.to_skinned_engine_asset("phase34_hero")?;
    let mut pack_builder = MoldPackBuilder::new();
    pack_builder.add_skinned_asset_extended(&hero_skinned, Some(&hero_ragdoll), &[]);
    let pack_bytes = pack_builder.to_bytes_indexed()?;

    let mut anim = animator_from_moldpack_asset(&pack_bytes, "phase34_hero")?;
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
    assert_eq!(anim.active_blend_space(), Some("locomotion"));

    // Advance into the stride and compare idle [0,0], mid-blend [0.75,0], and full run [1,0].
    for _ in 0..12 {
        anim.tick(1.0 / 60.0);
    }
    anim.set_blend_space_coords([0.0, 0.0]);
    let foot_at_idle = mat4_pos(&anim.bone_world_matrix("foot_l").unwrap());
    anim.set_blend_space_coords([0.75, 0.0]);
    let foot_at_mid = mat4_pos(&anim.bone_world_matrix("foot_l").unwrap());
    anim.set_blend_space_coords([1.0, 0.0]);
    let foot_at_run = mat4_pos(&anim.bone_world_matrix("foot_l").unwrap());
    assert!(
        dist3(foot_at_idle, foot_at_run) > 1e-3,
        "BlendSpace2D must transition foot stride between idle_breathe and run_cycle"
    );
    assert!(
        dist3(foot_at_mid, foot_at_idle) > 1e-4 && dist3(foot_at_mid, foot_at_run) > 1e-4,
        "BlendSpace2D midpoint [0.75, 0.0] must produce a distinct intermediate pose"
    );

    // 5. Masked upper-body overlay (`sword_slash`): lower body stays locked to base locomotion
    //    while upper body (`hand_r`) executes the slash.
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
    let mut base_only = anim.clone();
    anim.play_overlay_clip("sword_slash", UPPER_BODY_MASK, 1.0, true)?;
    assert_eq!(anim.active_overlay_clip(), Some("sword_slash"));

    for _ in 0..18 {
        base_only.tick(1.0 / 60.0);
        anim.tick(1.0 / 60.0);
    }
    let leg_base = mat4_pos(&base_only.bone_world_matrix("foot_l").unwrap());
    let leg_overlay = mat4_pos(&anim.bone_world_matrix("foot_l").unwrap());
    assert!(
        dist3(leg_base, leg_overlay) < 1e-5,
        "masked upper-body overlay must not perturb lower-body foot_l (diff={})",
        dist3(leg_base, leg_overlay)
    );
    let hand_base = mat4_pos(&base_only.bone_world_matrix("hand_r").unwrap());
    let hand_overlay = mat4_pos(&anim.bone_world_matrix("hand_r").unwrap());
    assert!(
        dist3(hand_base, hand_overlay) > 0.03,
        "masked sword_slash overlay must visibly swing hand_r (diff={})",
        dist3(hand_base, hand_overlay)
    );

    anim.set_overlay_weight(0.5);
    let hand_half = mat4_pos(&anim.bone_world_matrix("hand_r").unwrap());
    assert!(dist3(hand_half, hand_base) > 1e-3 && dist3(hand_half, hand_overlay) > 1e-3);

    anim.clear_overlay();
    assert_eq!(anim.active_overlay_clip(), None);
    let hand_cleared = mat4_pos(&anim.bone_world_matrix("hand_r").unwrap());
    assert!(
        dist3(hand_cleared, hand_base) < 1e-5,
        "clear_overlay must restore exact base locomotion pose"
    );

    // 6. Live 4-bone `apply_look_at` on `neck`, `head`, `eye_l`, `eye_r`.
    let mut look_anim = animator_from_moldpack_asset(&pack_bytes, "phase34_hero")?;
    let head_pos_before = mat4_pos(&look_anim.bone_world_matrix("head").unwrap());
    let head_fwd_before = normalize3(mat4_col1(&look_anim.bone_world_matrix("head").unwrap()));
    let eye_l_before = look_anim.bone_world_matrix("eye_l").unwrap();
    let eye_r_before = look_anim.bone_world_matrix("eye_r").unwrap();

    let target = [1.1_f32, 2.5, head_pos_before[2] + 0.35];
    let to_target = normalize3([
        target[0] - head_pos_before[0],
        target[1] - head_pos_before[1],
        target[2] - head_pos_before[2],
    ]);
    let look_cfg = LookAtConfig::default();
    let look = look_anim.apply_look_at(target, &look_cfg)?;
    assert_eq!(look.bones_affected, 4);
    assert!(!look.clamped);
    assert!(look.applied_yaw_rad > 0.15);
    assert!(look.applied_pitch_rad > 0.05);

    let head_fwd_after = normalize3(mat4_col1(&look_anim.bone_world_matrix("head").unwrap()));
    assert!(
        dot3(head_fwd_after, to_target) > dot3(head_fwd_before, to_target) + 0.05,
        "head forward vector must align closer to look target"
    );
    assert_ne!(
        look_anim.bone_world_matrix("eye_l").unwrap(),
        eye_l_before,
        "eye_l must rotate toward look target"
    );
    assert_ne!(
        look_anim.bone_world_matrix("eye_r").unwrap(),
        eye_r_before,
        "eye_r must rotate toward look target"
    );

    // Extreme behind-character target must clamp cleanly within anatomical limits.
    let mut clamped_anim = animator_from_moldpack_asset(&pack_bytes, "phase34_hero")?;
    let clamped_res = clamped_anim.apply_look_at([-2.0, -3.0, 2.5], &look_cfg)?;
    assert_eq!(clamped_res.bones_affected, 4);
    assert!(clamped_res.clamped);
    assert!(clamped_res.applied_yaw_rad.abs() <= look_cfg.max_yaw_rad + 1e-4);
    assert!(clamped_res.applied_pitch_rad.abs() <= look_cfg.max_pitch_rad + 1e-4);

    Ok(())
}
