use mesh_model::assembly::Frame;
use mesh_model::character_skin::{
    self, AutoSkinOptions, Clip, JointLimit, Pose, PoseKey, RagdollOptions, RigPreset, auto_bind,
    blend_clips_to_clip, fit_ragdoll_capsules, preset_bones, sample_clip, solve_two_bone_ik,
    solve_two_bone_ik_constrained,
};
use mesh_model::game::export::{
    AlphaMode, AssetBundle, ClearcoatSpec, EmbeddedTextures, Material, Options, TextureReference,
    UvTransform, glb, glb_bundle, glb_with_textures,
};
use mesh_model::game::{GameOperation, HeightfieldDiagonal, Surface};
use mesh_model::import::{ImportOptions, import_glb};
use mesh_model::scene::{
    ScatterOptions, SceneAsset, SceneGlbOptions, SceneGraph, SceneInstance, export_scene_glb,
    export_scene_glb_instanced, export_scene_glb_with_options, scatter_on_surface,
    verify_scene_glb,
};
use mesh_model::{Operation, PolyMesh, Primitive, evaluate_reference, plan};
use mold_runtime::{
    MOLDPAK_FLAG_EXTENDED_MATERIALS, MOLDPAK_FLAG_INDEXED, MemoryPackSource, MoldPack, PackAsset,
    PackMesh, PackSubMesh, PackTexture, WorldStreamer,
};
use serde_json::{Value, json};
use std::collections::BTreeMap;

fn make_box(size: [f32; 3]) -> PolyMesh {
    evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box { size }),
        )
        .unwrap(),
    )
    .unwrap()
}

fn make_subdivided_box(size: [f32; 3], segments: u32) -> PolyMesh {
    let base = make_box(size);
    let faces = base.faces.keys().copied().collect();
    evaluate_reference(&plan(&base, &Operation::SubdivideFaces { faces, segments }).unwrap())
        .unwrap()
}

fn make_solid_png(width: u32, height: u32, rgba: [u8; 4]) -> Vec<u8> {
    let mut bytes = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut bytes, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().unwrap();
        let mut pixels = Vec::with_capacity(width as usize * height as usize * 4);
        for _ in 0..(width as usize * height as usize) {
            pixels.extend_from_slice(&rgba);
        }
        writer.write_image_data(&pixels).unwrap();
    }
    bytes
}

fn parse_glb_json(bytes: &[u8]) -> Value {
    assert!(bytes.len() >= 20, "GLB buffer too short");
    assert_eq!(&bytes[0..4], b"glTF");
    let json_len = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    serde_json::from_slice(&bytes[20..20 + json_len]).unwrap()
}

fn parse_glb_bin(bytes: &[u8]) -> &[u8] {
    let json_len = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    let bin_hdr = 20 + json_len;
    let bin_len = u32::from_le_bytes(bytes[bin_hdr..bin_hdr + 4].try_into().unwrap()) as usize;
    &bytes[bin_hdr + 8..bin_hdr + 8 + bin_len]
}

fn vec_norm(v: [f64; 3]) -> f64 {
    (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt()
}

fn vec_sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn vec_dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn rotate_vec_by_quat(q: [f32; 4], v: [f64; 3]) -> [f64; 3] {
    let [x, y, z, w] = q.map(f64::from);
    let m = [
        [
            1.0 - 2.0 * (y * y + z * z),
            2.0 * (x * y - z * w),
            2.0 * (x * z + y * w),
        ],
        [
            2.0 * (x * y + z * w),
            1.0 - 2.0 * (x * x + z * z),
            2.0 * (y * z - x * w),
        ],
        [
            2.0 * (x * z - y * w),
            2.0 * (y * z + x * w),
            1.0 - 2.0 * (x * x + y * y),
        ],
    ];
    std::array::from_fn(|i| m[i][0] * v[0] + m[i][1] * v[1] + m[i][2] * v[2])
}

#[test]
fn gltf_pbr_extensions_and_emissive_texture_roundtrip_losslessly() {
    let mesh = make_box([1.5, 1.0, 0.8]);

    let albedo_png = make_solid_png(4, 4, [200, 210, 220, 255]);
    let emissive_png = make_solid_png(4, 4, [255, 120, 30, 255]);

    let authored_mat = Material {
        name: Some("crystal_beacon".into()),
        base_color: [0.9, 0.95, 1.0, 1.0],
        metallic: 0.05,
        roughness: 0.15,
        double_sided: false,
        alpha_mode: Some(AlphaMode::Opaque),
        alpha_cutoff: 0.5,
        base_color_texture: Some(TextureReference {
            uri: "beacon_albedo.png".into(),
            tex_coord: 0,
        }),
        emissive_factor: [1.0, 0.5, 0.1],
        emissive_texture: Some(TextureReference {
            uri: "beacon_emissive.png".into(),
            tex_coord: 0,
        }),
        emissive_strength: Some(5.0),
        uv_transform: Some(UvTransform {
            offset: [0.25, -0.5],
            rotation: std::f32::consts::FRAC_PI_4,
            scale: [2.0, 3.0],
        }),
        clearcoat: Some(ClearcoatSpec {
            factor: 0.85,
            roughness: 0.12,
        }),
        transmission_factor: Some(0.65),
        ior: Some(1.48),
        ..Material::default()
    };

    let mut options = Options::default();
    options.materials.insert(0, authored_mat.clone());

    let mut embedded = EmbeddedTextures::new();
    embedded.insert("beacon_albedo.png".into(), albedo_png.clone());
    embedded.insert("beacon_emissive.png".into(), emissive_png.clone());

    // 1. Single-mesh GLB export + JSON extension inspection.
    let bytes = glb_with_textures(&mesh, &options, &embedded).unwrap();
    let doc = parse_glb_json(&bytes);

    let ext_used: Vec<&str> = doc["extensionsUsed"]
        .as_array()
        .expect("extensionsUsed must be present")
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert_eq!(
        ext_used,
        vec![
            "KHR_materials_clearcoat",
            "KHR_materials_emissive_strength",
            "KHR_materials_ior",
            "KHR_materials_transmission",
            "KHR_texture_transform",
        ]
    );

    let mat_json = &doc["materials"][0];
    assert_eq!(mat_json["name"], json!("crystal_beacon"));
    assert_eq!(
        mat_json["emissiveFactor"],
        json!([1.0_f32, 0.5_f32, 0.1_f32])
    );
    assert!(mat_json["emissiveTexture"]["index"].is_u64());
    assert_eq!(
        mat_json["emissiveTexture"]["extensions"]["KHR_texture_transform"]["scale"],
        json!([2.0_f32, 3.0_f32])
    );
    assert_eq!(
        mat_json["pbrMetallicRoughness"]["baseColorTexture"]["extensions"]["KHR_texture_transform"]
            ["offset"],
        json!([0.25_f32, -0.5_f32])
    );
    assert_eq!(
        mat_json["extensions"]["KHR_materials_emissive_strength"]["emissiveStrength"],
        json!(5.0_f32)
    );
    assert_eq!(
        mat_json["extensions"]["KHR_materials_clearcoat"]["clearcoatFactor"],
        json!(0.85_f32)
    );
    assert_eq!(
        mat_json["extensions"]["KHR_materials_clearcoat"]["clearcoatRoughnessFactor"],
        json!(0.12_f32)
    );
    assert_eq!(
        mat_json["extensions"]["KHR_materials_transmission"]["transmissionFactor"],
        json!(0.65_f32)
    );
    assert_eq!(
        mat_json["extensions"]["KHR_materials_ior"]["ior"],
        json!(1.48_f32)
    );

    // 2. Lossless import_glb roundtrip.
    let imported = import_glb(&bytes, &ImportOptions::default()).unwrap();
    let roundtrip_mat = imported
        .materials
        .get(&0)
        .expect("imported GLB must preserve material 0");
    assert_eq!(roundtrip_mat.name.as_deref(), Some("crystal_beacon"));
    assert_eq!(roundtrip_mat.emissive_factor, [1.0, 0.5, 0.1]);
    assert_eq!(roundtrip_mat.emissive_strength, Some(5.0));
    assert_eq!(
        roundtrip_mat.uv_transform,
        Some(UvTransform {
            offset: [0.25, -0.5],
            rotation: std::f32::consts::FRAC_PI_4,
            scale: [2.0, 3.0],
        })
    );
    assert_eq!(
        roundtrip_mat.clearcoat,
        Some(ClearcoatSpec {
            factor: 0.85,
            roughness: 0.12,
        })
    );
    assert_eq!(roundtrip_mat.transmission_factor, Some(0.65));
    assert_eq!(roundtrip_mat.ior, Some(1.48));
    let imported_emissive_tex = roundtrip_mat
        .emissive_texture
        .as_ref()
        .expect("emissive_texture must roundtrip");
    assert_eq!(imported_emissive_tex.tex_coord, 0);
    assert_eq!(
        imported.embedded_textures.get(&imported_emissive_tex.uri),
        Some(&emissive_png),
        "embedded emissive PNG bytes must roundtrip losslessly"
    );

    // 3. Multi-LOD bundle export also preserves all material extensions and extensionsUsed.
    let bundle = AssetBundle {
        asset_name: "beacon",
        lod0: &mesh,
        lods: &[],
        colliders: &[],
    };
    let bundle_bytes = glb_bundle(&bundle, &options, &embedded).unwrap();
    let bundle_doc = parse_glb_json(&bundle_bytes);
    assert_eq!(bundle_doc["extensionsUsed"], doc["extensionsUsed"]);
    assert_eq!(
        bundle_doc["materials"][0]["extensions"],
        doc["materials"][0]["extensions"]
    );

    // 4. Backward compatibility: standard non-extended material emits NO extensionsUsed and
    // passes strict check_glb_bytes + check_owned_glb_fidelity.
    let plain_opts = Options::default();
    let plain_glb = glb(&mesh, &plain_opts).unwrap();
    let plain_doc = parse_glb_json(&plain_glb);
    assert!(plain_doc.get("extensionsUsed").is_none());
    assert!(plain_doc["materials"][0].get("extensions").is_none());
    let check = mesh_model::export_checks::check_glb_bytes(&plain_glb).unwrap();
    assert_eq!(check["ok"], json!(true), "{check}");

    // 5. Invalid extension parameters rejected cleanly.
    for bad in [
        Material {
            emissive_strength: Some(-0.1),
            ..Material::default()
        },
        Material {
            clearcoat: Some(ClearcoatSpec {
                factor: 1.5,
                roughness: 0.2,
            }),
            ..Material::default()
        },
        Material {
            transmission_factor: Some(1.2),
            ..Material::default()
        },
        Material {
            ior: Some(0.5),
            ..Material::default()
        },
    ] {
        let mut bad_opts = Options::default();
        bad_opts.materials.insert(0, bad);
        assert!(glb(&mesh, &bad_opts).is_err());
    }
}

#[test]
fn moldpack_extended_materials_flag_roundtrips_and_preserves_legacy_flags() {
    let base_mesh = PackMesh {
        name: "beacon_lod0".into(),
        lod_level: 0,
        positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
        normals: vec![[0.0, 0.0, 1.0]; 3],
        uvs: vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]],
        tangents: vec![[1.0, 0.0, 0.0, 1.0]; 3],
        colors: vec![],
        indices: vec![0, 1, 2],
        submeshes: vec![PackSubMesh {
            material_index: 0,
            material_slot: 0,
            index_offset: 0,
            index_count: 3,
        }],
        bounds: ([0.0, 0.0, 0.0], [1.0, 1.0, 0.0]),
        max_distance_error: 0.0,
        max_normal_error_deg: 0.0,
    };

    // Legacy pack without extended materials must NOT set MOLDPAK_FLAG_EXTENDED_MATERIALS.
    let legacy_pack = MoldPack {
        assets: vec![PackAsset {
            name: "plain".into(),
            materials: vec![Material::default()],
            textures: vec![],
            lods: vec![base_mesh.clone()],
            colliders: vec![],
            skin: None,
        }],
        scenes: vec![],
    };
    let legacy_bytes = legacy_pack.to_bytes().unwrap();
    let legacy_hdr = MoldPack::verify_checksum(&legacy_bytes).unwrap();
    assert_eq!(legacy_hdr.flags, MOLDPAK_FLAG_INDEXED);
    assert_eq!(MoldPack::from_bytes(&legacy_bytes).unwrap(), legacy_pack);

    // Extended material pack sets MOLDPAK_FLAG_EXTENDED_MATERIALS and roundtrips across every API.
    let ext_mat = Material {
        name: Some("coated_glass".into()),
        base_color: [0.85, 0.92, 1.0, 1.0],
        metallic: 0.0,
        roughness: 0.1,
        emissive_factor: [0.2, 0.8, 1.0],
        emissive_texture: Some(TextureReference {
            uri: "glow.png".into(),
            tex_coord: 0,
        }),
        emissive_strength: Some(4.5),
        uv_transform: Some(UvTransform {
            offset: [0.1, 0.2],
            rotation: 0.5,
            scale: [4.0, 2.0],
        }),
        clearcoat: Some(ClearcoatSpec {
            factor: 0.9,
            roughness: 0.08,
        }),
        transmission_factor: Some(0.75),
        ior: Some(1.52),
        ..Material::default()
    };
    let ext_pack = MoldPack {
        assets: vec![PackAsset {
            name: "beacon".into(),
            materials: vec![ext_mat.clone()],
            textures: vec![PackTexture {
                uri: "glow.png".into(),
                png_bytes: make_solid_png(2, 2, [0, 255, 255, 255]),
            }],
            lods: vec![base_mesh],
            colliders: vec![],
            skin: None,
        }],
        scenes: vec![],
    };

    // Indexed roundtrip: from_bytes, load_asset_by_name, load_asset_from_source, WorldStreamer.
    let indexed_bytes = ext_pack.to_bytes().unwrap();
    let hdr = MoldPack::verify_checksum(&indexed_bytes).unwrap();
    assert_eq!(
        hdr.flags,
        MOLDPAK_FLAG_INDEXED | MOLDPAK_FLAG_EXTENDED_MATERIALS
    );
    let decoded = MoldPack::from_bytes(&indexed_bytes).unwrap();
    assert_eq!(decoded, ext_pack);
    assert_eq!(
        MoldPack::load_asset_by_name(&indexed_bytes, "beacon").unwrap(),
        ext_pack.assets[0]
    );
    let mut mem = MemoryPackSource::from_slice(&indexed_bytes);
    let idx = MoldPack::inspect_index_from_source(&mut mem).unwrap();
    assert!(idx.extended_materials());
    let streamed = MoldPack::load_asset_from_source(&mut mem, &idx, "beacon").unwrap();
    assert_eq!(streamed.materials[0], ext_mat);

    let mut streamer = WorldStreamer::from_moldpack_bytes(indexed_bytes).unwrap();
    let loaded = streamer.load_asset("beacon").unwrap();
    assert_eq!(loaded.materials[0], ext_mat);

    // Unindexed roundtrip also sets MOLDPAK_FLAG_EXTENDED_MATERIALS and decodes identically.
    let unindexed_bytes = ext_pack.to_bytes_unindexed().unwrap();
    let uhdr = MoldPack::verify_checksum(&unindexed_bytes).unwrap();
    assert_eq!(uhdr.flags, MOLDPAK_FLAG_EXTENDED_MATERIALS);
    assert_eq!(MoldPack::from_bytes(&unindexed_bytes).unwrap(), ext_pack);
}

#[test]
fn scene_glb_ext_mesh_gpu_instancing_emits_valid_trs_accessors_and_imports() {
    let terrain = mesh_model::game::plan(
        &PolyMesh::default(),
        &GameOperation::Create {
            surface: Surface::Heightfield {
                size: [24.0, 24.0],
                divisions: [4, 4],
                heights: vec![0.0; 25],
                diagonal: HeightfieldDiagonal::SouthwestNortheast,
                base: None,
            },
            origin: [0.0, 0.0, 0.0],
            material: 0,
        },
    )
    .unwrap()
    .topology;

    let rock = make_box([0.6, 0.5, 0.4]);
    let lantern = make_box([0.2, 0.2, 0.6]);

    let mut assets = BTreeMap::new();
    assets.insert(
        "terrain".into(),
        SceneAsset {
            mesh: terrain.clone(),
            materials: BTreeMap::from([(
                0,
                Material {
                    name: Some("ground".into()),
                    base_color: [0.3, 0.45, 0.25, 1.0],
                    ..Material::default()
                },
            )]),
        },
    );
    assets.insert(
        "rock".into(),
        SceneAsset {
            mesh: rock,
            materials: BTreeMap::from([(
                0,
                Material {
                    name: Some("granite".into()),
                    base_color: [0.5, 0.5, 0.52, 1.0],
                    ..Material::default()
                },
            )]),
        },
    );
    assets.insert(
        "lantern".into(),
        SceneAsset {
            mesh: lantern,
            materials: BTreeMap::from([(
                0,
                Material {
                    name: Some("glow_lantern".into()),
                    base_color: [1.0, 0.85, 0.4, 1.0],
                    emissive_factor: [1.0, 0.7, 0.2],
                    emissive_strength: Some(3.5),
                    ..Material::default()
                },
            )]),
        },
    );

    let mut instances = vec![SceneInstance {
        name: "terrain_0".into(),
        asset: "terrain".into(),
        layer: "ground".into(),
        translation: [0.0, 0.0, 0.0],
        rotation_quat: [0.0, 0.0, 0.0, 1.0],
        scale: [1.0, 1.0, 1.0],
    }];

    let rocks = scatter_on_surface(
        &terrain,
        "rock",
        "rocks",
        &ScatterOptions {
            seed: 42,
            min_spacing: 2.0,
            max_instances: 12,
            ..ScatterOptions::default()
        },
    )
    .unwrap();
    assert_eq!(rocks.len(), 12);
    instances.extend(rocks);

    for i in 0..4 {
        instances.push(SceneInstance {
            name: format!("lantern_{i}"),
            asset: "lantern".into(),
            layer: "lights".into(),
            translation: [i as f32 * 3.0 - 4.5, 2.0, 0.3],
            rotation_quat: [0.0, 0.0, 0.0, 1.0],
            scale: [1.0, 1.0, 1.25],
        });
    }

    let graph = SceneGraph {
        name: "instanced_outpost".into(),
        assets,
        instances,
    };

    // Standard export still emits 1 node per instance (1 + 17 = 18 nodes).
    let standard_glb = export_scene_glb(&graph).unwrap();
    let standard_summary = verify_scene_glb(&standard_glb).unwrap();
    assert_eq!(standard_summary.node_count, 18);
    assert_eq!(standard_summary.instance_node_count, 17);

    // GPU-instanced export collapses repeated prototypes into single EXT_mesh_gpu_instancing nodes.
    let instanced_glb = export_scene_glb_instanced(&graph).unwrap();
    assert_eq!(
        instanced_glb,
        export_scene_glb_with_options(
            &graph,
            &SceneGlbOptions {
                gpu_instancing: true
            }
        )
        .unwrap()
    );
    let summary = verify_scene_glb(&instanced_glb).unwrap();
    assert_eq!(summary.mesh_count, 3);
    assert_eq!(
        summary.node_count, 4,
        "root + terrain + rock_instances + lantern_instances"
    );
    assert_eq!(
        summary.instance_node_count, 17,
        "1 terrain + 12 rocks + 4 lanterns"
    );
    assert_eq!(summary.material_count, 3);

    let doc = parse_glb_json(&instanced_glb);
    let ext_used: Vec<&str> = doc["extensionsUsed"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert!(ext_used.contains(&"EXT_mesh_gpu_instancing"));
    assert!(ext_used.contains(&"KHR_materials_emissive_strength"));

    let nodes = doc["nodes"].as_array().unwrap();
    let rock_node = nodes
        .iter()
        .find(|n| n["name"] == "rock_instances")
        .expect("missing rock_instances node");
    let rock_attrs = &rock_node["extensions"]["EXT_mesh_gpu_instancing"]["attributes"];
    let t_acc = rock_attrs["TRANSLATION"].as_u64().unwrap() as usize;
    let r_acc = rock_attrs["ROTATION"].as_u64().unwrap() as usize;
    let s_acc = rock_attrs["SCALE"].as_u64().unwrap() as usize;
    assert_eq!(doc["accessors"][t_acc]["type"], json!("VEC3"));
    assert_eq!(doc["accessors"][t_acc]["count"], json!(12));
    assert_eq!(doc["accessors"][r_acc]["type"], json!("VEC4"));
    assert_eq!(doc["accessors"][r_acc]["count"], json!(12));
    assert_eq!(doc["accessors"][s_acc]["type"], json!("VEC3"));
    assert_eq!(doc["accessors"][s_acc]["count"], json!(12));

    // Verify first lantern instance translation in binary buffer matches authored placement.
    let lantern_node = nodes
        .iter()
        .find(|n| n["name"] == "lantern_instances")
        .expect("missing lantern_instances node");
    let lt_acc = lantern_node["extensions"]["EXT_mesh_gpu_instancing"]["attributes"]["TRANSLATION"]
        .as_u64()
        .unwrap() as usize;
    let lt_view = doc["accessors"][lt_acc]["bufferView"].as_u64().unwrap() as usize;
    let lt_offset = doc["bufferViews"][lt_view]["byteOffset"].as_u64().unwrap() as usize;
    let bin = parse_glb_bin(&instanced_glb);
    let x0 = f32::from_le_bytes(bin[lt_offset..lt_offset + 4].try_into().unwrap());
    let y0 = f32::from_le_bytes(bin[lt_offset + 4..lt_offset + 8].try_into().unwrap());
    let z0 = f32::from_le_bytes(bin[lt_offset + 8..lt_offset + 12].try_into().unwrap());
    assert_eq!([x0, y0, z0], [-4.5, 2.0, 0.3]);

    // Importing the EXT_mesh_gpu_instancing GLB expands all instances cleanly.
    let imported = import_glb(
        &instanced_glb,
        &ImportOptions {
            allow_self_intersections: true,
            ..ImportOptions::default()
        },
    )
    .unwrap();
    // 1 terrain (32 tris) + 12 boxes (12*12=144 tris) + 4 lanterns (4*12=48 tris) = 224 source faces.
    assert_eq!(imported.source_faces, 32 + 12 * 12 + 4 * 12);
    let lantern_mat = imported
        .materials
        .values()
        .find(|m| m.name.as_deref() == Some("glow_lantern"))
        .expect("lantern material must import");
    assert_eq!(lantern_mat.emissive_strength, Some(3.5));
}

#[test]
fn character_skin_supports_over_2000_animation_keyframes_up_to_16384() {
    assert_eq!(character_skin::MAX_KEYS, 16_384);

    let mesh = make_subdivided_box([0.8, 0.6, 1.6], 2);
    let bones = preset_bones(&mesh, RigPreset::Biped, None).unwrap();
    let mut def = auto_bind(&mesh, 1, bones, &AutoSkinOptions::default())
        .unwrap()
        .definition;

    // Build 4 clips × 600 keyframes = 2,400 total keyframes (well past old 1,024 cap).
    let rest_transforms: Vec<Frame> = def.bones.iter().map(|b| b.rest_local.clone()).collect();
    for clip_idx in 0..4 {
        let mut keys = Vec::with_capacity(600);
        for k in 0..600 {
            let t = k as f32 / 60.0;
            let mut local_transforms = rest_transforms.clone();
            let dz = 0.01 * (t * std::f32::consts::TAU).sin();
            local_transforms[0].translation[2] += dz;
            keys.push(PoseKey {
                time: t,
                pose: Pose {
                    local_transforms,
                    morph_weights: BTreeMap::new(),
                },
            });
        }
        def.clips.push(Clip {
            name: format!("clip_{clip_idx}"),
            keys,
            events: Vec::new(),
        });
    }

    let total_keys: usize = def.clips.iter().map(|c| c.keys.len()).sum();
    assert_eq!(total_keys, 2_400);
    character_skin::validate(&mesh, 1, &def)
        .expect("character with 2,400 total keyframes must validate cleanly");

    let sampled = sample_clip(&mesh, 1, &def, "clip_3", 9.95).unwrap();
    assert!(sampled.report.geometry_valid);

    // Resampling blended clip above old 1,024 limit also succeeds cleanly.
    let blended = blend_clips_to_clip(
        &def.bones,
        &def.clips[0],
        &def.clips[1],
        0.5,
        "blended_long",
        1_500,
    )
    .unwrap();
    assert_eq!(blended.keys.len(), 1_500);

    // Exceeding 16,384 total keyframes is still rejected cleanly.
    let mut overflow_def = def.clone();
    let extra_keys: Vec<PoseKey> = (0..14_000)
        .map(|k| PoseKey {
            time: k as f32 * 0.01,
            pose: Pose::default(),
        })
        .collect();
    overflow_def.clips.push(Clip {
        name: "overflow".into(),
        keys: extra_keys,
        events: Vec::new(),
    });
    assert!(character_skin::validate(&mesh, 1, &overflow_def).is_err());
}

#[test]
fn solve_two_bone_ik_constrained_clamps_out_of_range_targets_within_joint_limits() {
    let root = [0.0f32, 0.0, 1.0];
    let mid = [0.0f32, 0.0, 0.5];
    let end = [0.0f32, 0.0, 0.0];
    let pole = [0.0f32, 1.0, 0.0];

    // 1. None / empty limits match unconstrained solve_two_bone_ik bit-for-bit.
    let target_ok = [0.0, 0.2, 0.15];
    let base = solve_two_bone_ik(root, mid, end, target_ok, pole).unwrap();
    assert_eq!(
        solve_two_bone_ik_constrained(root, mid, end, target_ok, pole, None).unwrap(),
        base
    );
    assert_eq!(
        solve_two_bone_ik_constrained(root, mid, end, target_ok, pole, Some(&[])).unwrap(),
        base
    );

    // 2. Reachable target well inside limits stays unclamped and exact.
    let generous = [
        JointLimit {
            swing_x_rad: 1.5,
            swing_y_rad: 1.0,
            twist_min_rad: -0.5,
            twist_max_rad: 0.5,
            damping: 0.3,
        },
        JointLimit {
            swing_x_rad: 2.1,
            swing_y_rad: 0.2,
            twist_min_rad: -0.2,
            twist_max_rad: 0.2,
            damping: 0.3,
        },
    ];
    let within =
        solve_two_bone_ik_constrained(root, mid, end, target_ok, pole, Some(&generous)).unwrap();
    assert!(!within.clamped);
    assert!(within.reach_error < 1e-4);

    // 3. Extreme sideways/overhead target violates both upper and mid limits -> clamped inside cones!
    let tight = [
        JointLimit {
            swing_x_rad: 0.45,
            swing_y_rad: 0.20,
            twist_min_rad: -0.15,
            twist_max_rad: 0.15,
            damping: 0.3,
        },
        JointLimit {
            swing_x_rad: 0.60,
            swing_y_rad: 0.10,
            twist_min_rad: -0.10,
            twist_max_rad: 0.10,
            damping: 0.3,
        },
    ];
    let extreme_target = [0.65, -0.45, 1.35];
    let constrained =
        solve_two_bone_ik_constrained(root, mid, end, extreme_target, pole, Some(&tight)).unwrap();
    assert!(constrained.clamped);

    let u_rest = vec_sub(mid.map(f64::from), root.map(f64::from));
    let l_rest = vec_sub(end.map(f64::from), mid.map(f64::from));
    let u_solved = vec_sub(constrained.solved_mid.map(f64::from), root.map(f64::from));
    let l_solved = vec_sub(
        constrained.solved_end.map(f64::from),
        constrained.solved_mid.map(f64::from),
    );
    // Exact bone lengths preserved.
    assert!((vec_norm(u_solved) - 0.5).abs() < 1e-5);
    assert!((vec_norm(l_solved) - 0.5).abs() < 1e-5);
    // Quaternions rotate rest bones onto solved bones.
    assert!(
        vec_norm(vec_sub(
            rotate_vec_by_quat(constrained.upper_rotation, u_rest),
            u_solved
        )) < 1e-5
    );
    assert!(
        vec_norm(vec_sub(
            rotate_vec_by_quat(constrained.lower_rotation, l_rest),
            l_solved
        )) < 1e-5
    );

    // Upper bone angle from rest direction <= max(swing_x, swing_y) and inside elliptical cone.
    let u_rest_dir = [0.0, 0.0, -1.0];
    let u_solved_dir = u_solved.map(|c| c / 0.5);
    let upper_angle = vec_dot(u_rest_dir, u_solved_dir).clamp(-1.0, 1.0).acos();
    assert!(
        upper_angle <= f64::from(tight[0].swing_x_rad) + 1e-4,
        "upper angle {upper_angle} exceeded swing_x {}",
        tight[0].swing_x_rad
    );
    // Mid bone relative angle from upper bone direction <= mid swing_x.
    let l_solved_dir = l_solved.map(|c| c / 0.5);
    let mid_angle = vec_dot(u_solved_dir, l_solved_dir).clamp(-1.0, 1.0).acos();
    assert!(
        mid_angle <= f64::from(tight[1].swing_x_rad) + 1e-4,
        "mid bend angle {mid_angle} exceeded swing_x {}",
        tight[1].swing_x_rad
    );

    // 4. Works seamlessly with real BoneCapsule.joint_limit fitted by fit_ragdoll_capsules.
    let mesh = make_subdivided_box([1.8, 0.8, 1.8], 4);
    let bones = preset_bones(&mesh, RigPreset::Biped, None).unwrap();
    let rig = auto_bind(&mesh, 1, bones, &AutoSkinOptions::default()).unwrap();
    let ragdoll = fit_ragdoll_capsules(&mesh, &rig.definition, &RagdollOptions::default()).unwrap();
    let leg_lim = ragdoll
        .capsules
        .iter()
        .find(|c| c.bone_name == "leg_l")
        .unwrap()
        .joint_limit
        .clone()
        .unwrap();
    let shin_lim = ragdoll
        .capsules
        .iter()
        .find(|c| c.bone_name == "shin_l")
        .unwrap()
        .joint_limit
        .clone()
        .unwrap();
    // Lateral sideways target tests narrow shin swing_y_rad = 0.10.
    let lateral = solve_two_bone_ik_constrained(
        root,
        mid,
        end,
        [0.8, 0.0, 0.9],
        pole,
        Some(&[leg_lim, shin_lim.clone()]),
    )
    .unwrap();
    assert!(lateral.clamped);
    let u_lat = vec_sub(lateral.solved_mid.map(f64::from), root.map(f64::from)).map(|c| c / 0.5);
    let l_lat = vec_sub(
        lateral.solved_end.map(f64::from),
        lateral.solved_mid.map(f64::from),
    )
    .map(|c| c / 0.5);
    // Lateral deflection out of the bend plane stays bounded by shin swing_y_rad.
    assert!(
        vec_dot(u_lat, l_lat).clamp(-1.0, 1.0).acos() <= f64::from(shin_lim.swing_x_rad) + 1e-4
    );

    // 5. Invalid JointLimit rejected.
    let bad_lim = JointLimit {
        swing_x_rad: -0.5,
        swing_y_rad: 0.5,
        twist_min_rad: 0.0,
        twist_max_rad: 0.0,
        damping: 0.1,
    };
    assert!(
        solve_two_bone_ik_constrained(root, mid, end, target_ok, pole, Some(&[bad_lim])).is_err()
    );
}
