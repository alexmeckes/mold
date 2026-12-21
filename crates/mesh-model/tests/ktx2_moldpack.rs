//! End-to-end integration tests for `MOLDPAK1` GPU block-compressed KTX2 (`BC1`/`BC4`/`BC5`)
//! texture packing, lazy byte-range streaming, VRAM compression ratios, and backward compatibility
//! with legacy PNG packs and `MOLDPAK_FLAG_WORLD_PHYSICS_NAV`.

use mesh_model::game::export::{Material, TextureReference};
use mesh_model::game::texture_compress::{
    KTX2_IDENTIFIER, VK_FORMAT_BC1_RGB_SRGB_BLOCK, VK_FORMAT_BC1_RGB_UNORM_BLOCK,
    VK_FORMAT_BC4_UNORM_BLOCK, VK_FORMAT_BC5_UNORM_BLOCK, inspect_ktx2, mip_level_count,
};
use mesh_model::moldpack::{
    MOLDPAK_FLAG_COMPRESSED_TEXTURES, MOLDPAK_FLAG_INDEXED, MOLDPAK_FLAG_WORLD_PHYSICS_NAV,
    MemoryPackSource, MoldPack, MoldPackBuilder, PackTextureFormat, WorldPhysicsNav,
    pack_asset_from_mesh,
};
use mesh_model::{Operation, PolyMesh, Primitive, plan_and_evaluate};
use mold_runtime::TrimeshBvh;
use std::collections::BTreeMap;

fn make_box_mesh() -> PolyMesh {
    let (_, mesh) = plan_and_evaluate(
        &PolyMesh::default(),
        &Operation::Primitive(Primitive::Box {
            size: [2.0, 2.0, 2.0],
        }),
    )
    .expect("box primitive");
    mesh
}

fn encode_rgb_png(width: u32, height: u32, rgb: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().expect("png header");
        writer.write_image_data(rgb).expect("png data");
    }
    out
}

fn encode_gray_png(width: u32, height: u32, gray: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(png::ColorType::Grayscale);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().expect("png header");
        writer.write_image_data(gray).expect("png data");
    }
    out
}

fn make_pbr_png_textures(size: u32) -> BTreeMap<String, Vec<u8>> {
    let w = size as usize;
    let h = size as usize;

    let mut albedo = Vec::with_capacity(w * h * 3);
    let mut normal = Vec::with_capacity(w * h * 3);
    let mut ao = Vec::with_capacity(w * h);
    let mut mr = Vec::with_capacity(w * h * 3);

    for y in 0..h {
        for x in 0..w {
            let u = x as f32 / w as f32;
            let v = y as f32 / h as f32;
            // Textured painted steel albedo
            let r = (70.0 + 140.0 * u + 20.0 * (v * 12.0).sin().abs()).clamp(0.0, 255.0) as u8;
            let g = (95.0 + 90.0 * v).clamp(0.0, 255.0) as u8;
            let b = (110.0 + 80.0 * (1.0 - u)).clamp(0.0, 255.0) as u8;
            albedo.extend_from_slice(&[r, g, b]);

            // Smooth tangent-space normal perturbation
            let nx = (128.0 + 36.0 * (u * std::f32::consts::TAU * 3.0).sin()) as u8;
            let ny = (128.0 + 36.0 * (v * std::f32::consts::TAU * 3.0).cos()) as u8;
            normal.extend_from_slice(&[nx, ny, 248]);

            // Crevice AO map
            let ao_val = (140.0 + 110.0 * (u * v).sqrt()).clamp(0.0, 255.0) as u8;
            ao.push(ao_val);

            // glTF linear metallic-roughness (G = roughness, B = metallic)
            let rough = (100.0 + 120.0 * u) as u8;
            let metal = if (x / 16 + y / 16) % 2 == 0 { 220 } else { 30 };
            mr.extend_from_slice(&[0, rough, metal]);
        }
    }

    let mut embedded = BTreeMap::new();
    embedded.insert(
        "armor_albedo.png".to_owned(),
        encode_rgb_png(size, size, &albedo),
    );
    embedded.insert(
        "armor_normal.png".to_owned(),
        encode_rgb_png(size, size, &normal),
    );
    embedded.insert("armor_ao.png".to_owned(), encode_gray_png(size, size, &ao));
    embedded.insert("armor_mr.png".to_owned(), encode_rgb_png(size, size, &mr));
    embedded
}

#[test]
fn moldpack_ktx2_bcn_roundtrip_vram_ratio_and_lazy_streaming() {
    let mesh = make_box_mesh();
    let tex_size = 128u32;
    let embedded = make_pbr_png_textures(tex_size);

    let mat = Material {
        name: Some("armor_plate".to_owned()),
        base_color_texture: Some(TextureReference {
            uri: "armor_albedo.png".to_owned(),
            tex_coord: 0,
        }),
        normal_texture: Some(TextureReference {
            uri: "armor_normal.png".to_owned(),
            tex_coord: 0,
        }),
        occlusion_texture: Some(TextureReference {
            uri: "armor_ao.png".to_owned(),
            tex_coord: 0,
        }),
        metallic_roughness_texture: Some(TextureReference {
            uri: "armor_mr.png".to_owned(),
            tex_coord: 0,
        }),
        ..Material::default()
    };
    let mut materials = BTreeMap::new();
    materials.insert(0u32, mat);

    let asset = pack_asset_from_mesh(
        "knight_shield",
        &mesh,
        &[],
        &[],
        &materials,
        &embedded,
        None,
    )
    .expect("pack_asset_from_mesh");

    // 1. Legacy pack without KTX2 must NOT set MOLDPAK_FLAG_COMPRESSED_TEXTURES.
    let legacy_pack = MoldPack {
        assets: vec![asset.clone()],
        scenes: Vec::new(),
    };
    let legacy_bytes = legacy_pack.to_bytes().expect("legacy to_bytes");
    let legacy_hdr = MoldPack::inspect_header(&legacy_bytes).expect("legacy header");
    assert_eq!(legacy_hdr.flags & MOLDPAK_FLAG_COMPRESSED_TEXTURES, 0);
    let (_, legacy_compressed) =
        MoldPack::from_bytes_with_compressed_textures(&legacy_bytes).expect("legacy decode");
    assert!(legacy_compressed.is_empty());

    // 2. Compress all 4 PBR maps via MoldPackBuilder::compress_textures_ktx2().
    let mut builder = MoldPackBuilder::new();
    builder.add_asset(asset);
    let compressed_count = builder
        .compress_textures_ktx2()
        .expect("compress_textures_ktx2");
    assert_eq!(compressed_count, 4);

    let packed_bytes = builder.to_bytes().expect("builder to_bytes");
    let index = MoldPack::inspect_index(&packed_bytes).expect("inspect_index");
    assert!(index.compressed_textures());
    assert_ne!(index.header.flags & MOLDPAK_FLAG_INDEXED, 0);
    assert_ne!(index.header.flags & MOLDPAK_FLAG_COMPRESSED_TEXTURES, 0);

    // 3. Full roundtrip decode + backward-compatible MoldPack::from_bytes().
    let legacy_decoded =
        MoldPack::from_bytes(&packed_bytes).expect("backward-compatible from_bytes");
    assert_eq!(legacy_decoded.assets.len(), 1);
    assert_eq!(legacy_decoded.assets[0].textures.len(), 4);

    let (decoded_pack, decoded_ktx2) = MoldPack::from_bytes_with_compressed_textures(&packed_bytes)
        .expect("from_bytes_with_compressed_textures");
    assert_eq!(decoded_pack, legacy_decoded);
    assert_eq!(decoded_ktx2.len(), 4);

    // 4. Verify every KTX2 header, VkFormat, mipmap chain, and 4x–8x GPU VRAM savings.
    let expected_mips = mip_level_count(tex_size, tex_size);
    let mut total_raw_vram = 0u64;
    let mut total_compressed_vram = 0u64;
    for tex in &decoded_ktx2 {
        assert_eq!(tex.asset_name, "knight_shield");
        assert_eq!(tex.width, tex_size);
        assert_eq!(tex.height, tex_size);
        assert_eq!(tex.mip_levels, expected_mips);
        assert_eq!(&tex.ktx2_bytes[..12], KTX2_IDENTIFIER);

        let summary = inspect_ktx2(&tex.ktx2_bytes).expect("inspect_ktx2");
        assert_eq!(summary.pixel_width, tex_size);
        assert_eq!(summary.pixel_height, tex_size);
        assert_eq!(summary.level_count, expected_mips);

        let raw_vram = tex.uncompressed_rgba8_vram_bytes();
        let comp_vram = tex.compressed_vram_bytes();
        let ratio = raw_vram as f64 / comp_vram as f64;
        total_raw_vram += raw_vram;
        total_compressed_vram += comp_vram;

        match tex.uri.as_str() {
            "armor_albedo.png" => {
                assert_eq!(tex.format, PackTextureFormat::Ktx2Bc1);
                assert_eq!(summary.vk_format, VK_FORMAT_BC1_RGB_SRGB_BLOCK);
                assert!((7.5..=8.1).contains(&ratio), "BC1 VRAM ratio={ratio:.2}x");
            }
            "armor_mr.png" => {
                assert_eq!(tex.format, PackTextureFormat::Ktx2Bc1);
                assert_eq!(summary.vk_format, VK_FORMAT_BC1_RGB_UNORM_BLOCK);
                assert!(
                    (7.5..=8.1).contains(&ratio),
                    "BC1 linear VRAM ratio={ratio:.2}x"
                );
            }
            "armor_ao.png" => {
                assert_eq!(tex.format, PackTextureFormat::Ktx2Bc4);
                assert_eq!(summary.vk_format, VK_FORMAT_BC4_UNORM_BLOCK);
                assert!((7.5..=8.1).contains(&ratio), "BC4 VRAM ratio={ratio:.2}x");
            }
            "armor_normal.png" => {
                assert_eq!(tex.format, PackTextureFormat::Ktx2Bc5);
                assert_eq!(summary.vk_format, VK_FORMAT_BC5_UNORM_BLOCK);
                assert!((3.8..=4.1).contains(&ratio), "BC5 VRAM ratio={ratio:.2}x");
            }
            other => panic!("unexpected texture URI {other}"),
        }
    }

    let overall_vram_ratio = total_raw_vram as f64 / total_compressed_vram as f64;
    assert!(
        (6.0..=7.0).contains(&overall_vram_ratio),
        "expected ~6.4x combined BC1/BC4/BC5 VRAM reduction, got {overall_vram_ratio:.2}x"
    );

    // 5. Lazy byte-range streaming via MemoryPackSource reads ONLY header + footer + KTX2 section.
    let mut source = MemoryPackSource::from_slice(&packed_bytes);
    let streamed = MoldPack::load_compressed_textures_from_source(&mut source)
        .expect("lazy load_compressed_textures_from_source");
    assert_eq!(streamed, decoded_ktx2);
    assert!(
        source.bytes_read() < packed_bytes.len() as u64,
        "lazy KTX2 streaming should not read full archive ({} vs {})",
        source.bytes_read(),
        packed_bytes.len()
    );

    println!(
        "KTX2 MOLDPAK ({tex_size}x{tex_size}, {expected_mips} mips): raw_vram={total_raw_vram}B, compressed_vram={total_compressed_vram}B ({overall_vram_ratio:.2}x reduction), lazy_read={}B/{}B",
        source.bytes_read(),
        packed_bytes.len()
    );
}

#[test]
fn moldpack_combined_world_physics_nav_and_compressed_textures_roundtrip() {
    let mesh = make_box_mesh();
    let embedded = make_pbr_png_textures(64);
    let mut materials = BTreeMap::new();
    materials.insert(
        0u32,
        Material {
            name: Some("stone".to_owned()),
            base_color_texture: Some(TextureReference {
                uri: "armor_albedo.png".to_owned(),
                tex_coord: 0,
            }),
            normal_texture: Some(TextureReference {
                uri: "armor_normal.png".to_owned(),
                tex_coord: 0,
            }),
            ..Material::default()
        },
    );
    let asset =
        pack_asset_from_mesh("bastion", &mesh, &[], &[], &materials, &embedded, None).unwrap();

    let bvh = TrimeshBvh::build(
        vec![[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [0.0, 2.0, 0.0]],
        vec![[0, 1, 2]],
    )
    .expect("build TrimeshBvh");
    let mut world = WorldPhysicsNav::default();
    world
        .trimesh_bvhs
        .insert("bastion_col".to_owned(), bvh.clone());

    let mut builder = MoldPackBuilder::new();
    builder.add_asset(asset).with_world_data(world.clone());
    builder.compress_textures_ktx2().expect("compress ktx2");
    let bytes = builder.to_bytes().expect("to_bytes");

    let hdr = MoldPack::inspect_header(&bytes).expect("inspect_header");
    assert_ne!(hdr.flags & MOLDPAK_FLAG_WORLD_PHYSICS_NAV, 0);
    assert_ne!(hdr.flags & MOLDPAK_FLAG_COMPRESSED_TEXTURES, 0);

    let (pack, decoded_world, decoded_ktx2) =
        MoldPack::from_bytes_with_extensions(&bytes).expect("from_bytes_with_extensions");
    assert_eq!(pack.assets.len(), 1);
    assert_eq!(decoded_world, world);
    assert_eq!(decoded_ktx2.len(), 4);

    // Lazy stream BOTH trailing sections independently via PackSource.
    let mut src_world = MemoryPackSource::from_slice(&bytes);
    let lazy_world =
        MoldPack::load_world_data_from_source(&mut src_world).expect("lazy world load");
    assert_eq!(lazy_world, world);
    assert!(src_world.bytes_read() < bytes.len() as u64);

    let mut src_ktx = MemoryPackSource::from_slice(&bytes);
    let lazy_ktx =
        MoldPack::load_compressed_textures_from_source(&mut src_ktx).expect("lazy ktx2 load");
    assert_eq!(lazy_ktx, decoded_ktx2);
    assert!(src_ktx.bytes_read() < bytes.len() as u64);
}
