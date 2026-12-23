use mesh_model::game::export::{EmbeddedTextures, Material, TextureReference};
use mesh_model::game::{
    BcnFormat, VK_FORMAT_BC7_SRGB_BLOCK, VK_FORMAT_BC7_UNORM_BLOCK, bc7_block_mode,
    compute_psnr_u8, decode_bc1_image, decode_bc7_image_rgba, encode_bc1_image,
    encode_bc7_image_rgba, extract_ktx2_level, inspect_ktx2, mip_level_count, write_ktx2_bc7,
};
use mesh_model::moldpack::{
    MOLDPAK_FLAG_COMPRESSED_TEXTURES, MoldPack, MoldPackBuilder, PackTextureFormat,
    pack_asset_from_mesh,
};
use mesh_model::{Operation, PolyMesh, Primitive, plan_and_evaluate};
use std::collections::BTreeMap;

fn encode_rgba_png(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().expect("png header");
        writer.write_image_data(rgba).expect("png data");
    }
    out
}

fn make_skin_gradient_rgba(width: u32, height: u32) -> Vec<u8> {
    let mut rgba = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        let fy = y as f64 / (height - 1).max(1) as f64;
        for x in 0..width {
            let fx = x as f64 / (width - 1).max(1) as f64;
            // Subtle warm skin/albedo tone gradient where BC1 5:6:5 quantization causes visible banding.
            let r = (196.0 + 38.0 * fx - 14.0 * fy + 4.0 * (fx * std::f64::consts::TAU).sin())
                .round()
                .clamp(0.0, 255.0) as u8;
            let g = (146.0 + 32.0 * fx - 18.0 * fy + 3.0 * (fy * std::f64::consts::TAU).cos())
                .round()
                .clamp(0.0, 255.0) as u8;
            let b = (118.0 + 24.0 * fx - 16.0 * fy
                + 2.0 * ((fx + fy) * std::f64::consts::TAU).sin())
            .round()
            .clamp(0.0, 255.0) as u8;
            rgba.extend_from_slice(&[r, g, b, 255]);
        }
    }
    rgba
}

fn make_sharp_edges_rgba(width: u32, height: u32) -> Vec<u8> {
    let mut rgba = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            // Crisp diagonal trim seam between two shaded PBR regions (warm gold ramp vs cool slate ramp):
            // 2-subset BC7 Mode 1 / Mode 3 models both ramps independently across the sharp edge.
            let in_stripe = (x as i32 - y as i32).rem_euclid(16) < 6;
            let local_u = (x & 3) as u8;
            let local_v = (y & 3) as u8;
            let px = if in_stripe {
                [
                    236 - local_u * 12,
                    186 - local_u * 10,
                    52 + local_u * 6,
                    255,
                ]
            } else {
                [32 + local_v * 8, 64 + local_v * 14, 148 + local_v * 16, 255]
            };
            rgba.extend_from_slice(&px);
        }
    }
    rgba
}

fn rgba_to_rgb(rgba: &[u8]) -> Vec<u8> {
    let mut rgb = Vec::with_capacity((rgba.len() / 4) * 3);
    for px in rgba.as_chunks::<4>().0 {
        rgb.extend_from_slice(&px[..3]);
    }
    rgb
}

#[test]
fn bc7_beats_bc1_on_smooth_skin_gradient_and_sharp_edges() {
    let w = 128u32;
    let h = 128u32;

    // 1. Smooth skin/albedo gradient: BC7 must exceed 40 dB and decisively beat BC1.
    let skin_rgba = make_skin_gradient_rgba(w, h);
    let skin_rgb = rgba_to_rgb(&skin_rgba);

    let bc7_blocks = encode_bc7_image_rgba(w, h, &skin_rgba).expect("encode bc7 skin");
    let bc7_decoded = decode_bc7_image_rgba(w, h, &bc7_blocks).expect("decode bc7 skin");
    let bc7_skin_psnr = compute_psnr_u8(&skin_rgb, &rgba_to_rgb(&bc7_decoded)).expect("bc7 psnr");

    let bc1_blocks = encode_bc1_image(w, h, &skin_rgb).expect("encode bc1 skin");
    let bc1_decoded = decode_bc1_image(w, h, &bc1_blocks).expect("decode bc1 skin");
    let bc1_skin_psnr = compute_psnr_u8(&skin_rgb, &bc1_decoded).expect("bc1 psnr");

    println!(
        "BC7 vs BC1 smooth skin gradient ({w}x{h}): BC7={bc7_skin_psnr:.2} dB, BC1={bc1_skin_psnr:.2} dB (+{:.2} dB)",
        bc7_skin_psnr - bc1_skin_psnr
    );
    assert!(
        bc7_skin_psnr > 40.0,
        "BC7 smooth skin PSNR {bc7_skin_psnr:.2} dB must exceed 40 dB"
    );
    assert!(
        bc7_skin_psnr > bc1_skin_psnr + 4.0,
        "BC7 ({bc7_skin_psnr:.2} dB) must beat BC1 ({bc1_skin_psnr:.2} dB) by > 4 dB on smooth gradients"
    );

    // 2. Sharp two-tone trim edges: verify 2-subset Mode 1/3 kicks in and beats BC1.
    let edge_rgba = make_sharp_edges_rgba(w, h);
    let edge_rgb = rgba_to_rgb(&edge_rgba);

    let bc7_edge = encode_bc7_image_rgba(w, h, &edge_rgba).expect("encode bc7 edges");
    let bc7_edge_dec = decode_bc7_image_rgba(w, h, &bc7_edge).expect("decode bc7 edges");
    let bc7_edge_psnr =
        compute_psnr_u8(&edge_rgb, &rgba_to_rgb(&bc7_edge_dec)).expect("bc7 edge psnr");

    let bc1_edge = encode_bc1_image(w, h, &edge_rgb).expect("encode bc1 edges");
    let bc1_edge_dec = decode_bc1_image(w, h, &bc1_edge).expect("decode bc1 edges");
    let bc1_edge_psnr = compute_psnr_u8(&edge_rgb, &bc1_edge_dec).expect("bc1 edge psnr");

    let mut mode_counts = [0usize; 8];
    for blk in bc7_edge.as_chunks::<16>().0 {
        if let Some(m) = bc7_block_mode(blk) {
            mode_counts[usize::from(m)] += 1;
        }
    }
    println!(
        "BC7 vs BC1 sharp edges ({w}x{h}): BC7={bc7_edge_psnr:.2} dB, BC1={bc1_edge_psnr:.2} dB, modes(m1={}, m3={}, m6={})",
        mode_counts[1], mode_counts[3], mode_counts[6]
    );
    assert!(
        bc7_edge_psnr > 40.0,
        "BC7 sharp edge PSNR {bc7_edge_psnr:.2} dB must exceed 40 dB"
    );
    assert!(
        bc7_edge_psnr > bc1_edge_psnr,
        "BC7 ({bc7_edge_psnr:.2} dB) must beat BC1 ({bc1_edge_psnr:.2} dB) on sharp edges"
    );
    assert!(
        mode_counts[1] + mode_counts[3] > 0,
        "expected Mode 1 or Mode 3 2-subset blocks to be selected on sharp edges"
    );

    // 3. Bit-exact determinism.
    let bc7_again = encode_bc7_image_rgba(w, h, &skin_rgba).expect("encode bc7 repeat");
    assert_eq!(
        bc7_blocks, bc7_again,
        "BC7 encoding must be bit-exact deterministic"
    );
}

#[test]
fn bc7_preserves_smooth_alpha_and_writes_valid_ktx2_mip_chain() {
    let w = 64u32;
    let h = 64u32;
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            rgba.extend_from_slice(&[
                (40 + x * 3) as u8,
                (60 + y * 3) as u8,
                180,
                (20 + (x + y) * 2).min(255) as u8,
            ]);
        }
    }

    let ktx2_srgb = write_ktx2_bc7(w, h, &rgba, true, true).expect("write ktx2 bc7 srgb");
    let summary = inspect_ktx2(&ktx2_srgb).expect("inspect ktx2 bc7 srgb");
    assert_eq!(summary.vk_format, VK_FORMAT_BC7_SRGB_BLOCK);
    assert_eq!(BcnFormat::Bc7RgbaSrgb.vk_format(), VK_FORMAT_BC7_SRGB_BLOCK);
    assert_eq!(BcnFormat::Bc7RgbaSrgb.bytes_per_block(), 16);
    assert_eq!(summary.pixel_width, w);
    assert_eq!(summary.pixel_height, h);
    assert_eq!(summary.level_count, mip_level_count(w, h));
    assert_eq!(summary.level_count, 7);

    let lvl0 = extract_ktx2_level(&ktx2_srgb, 0).expect("extract level 0");
    let dec = decode_bc7_image_rgba(w, h, lvl0).expect("decode level 0");
    let psnr_rgba = compute_psnr_u8(&rgba, &dec).expect("rgba psnr");
    assert!(
        psnr_rgba > 42.0,
        "BC7 RGBA (with smooth alpha) PSNR {psnr_rgba:.2} dB must exceed 42 dB"
    );

    let ktx2_unorm = write_ktx2_bc7(w, h, &rgba, false, false).expect("write ktx2 bc7 unorm");
    let summary_u = inspect_ktx2(&ktx2_unorm).expect("inspect ktx2 bc7 unorm");
    assert_eq!(summary_u.vk_format, VK_FORMAT_BC7_UNORM_BLOCK);
    assert_eq!(summary_u.level_count, 1);
}

#[test]
fn moldpack_bc7_roundtrip_preserves_format_tags_and_backward_compat() {
    let (_, mesh) = plan_and_evaluate(
        &PolyMesh::default(),
        &Operation::Primitive(Primitive::Box {
            size: [1.0, 1.0, 1.0],
        }),
    )
    .expect("box primitive");
    let w = 32u32;
    let h = 32u32;
    let albedo_png = encode_rgba_png(w, h, &make_skin_gradient_rgba(w, h));
    let mr_png = encode_rgba_png(w, h, &[0, 180, 40, 255].repeat((w * h) as usize));
    let normal_png = encode_rgba_png(w, h, &[128, 128, 255, 255].repeat((w * h) as usize));
    let ao_png = encode_rgba_png(w, h, &[220, 220, 220, 255].repeat((w * h) as usize));

    let mut textures = EmbeddedTextures::new();
    textures.insert("hero_albedo.png".into(), albedo_png);
    textures.insert("hero_mr.png".into(), mr_png);
    textures.insert("hero_normal.png".into(), normal_png);
    textures.insert("hero_ao.png".into(), ao_png);

    let mut materials = BTreeMap::new();
    materials.insert(
        0,
        Material {
            name: Some("hero_skin".into()),
            base_color_texture: Some(TextureReference {
                uri: "hero_albedo.png".into(),
                tex_coord: 0,
            }),
            metallic_roughness_texture: Some(TextureReference {
                uri: "hero_mr.png".into(),
                tex_coord: 0,
            }),
            normal_texture: Some(TextureReference {
                uri: "hero_normal.png".into(),
                tex_coord: 0,
            }),
            occlusion_texture: Some(TextureReference {
                uri: "hero_ao.png".into(),
                tex_coord: 0,
            }),
            ..Default::default()
        },
    );

    let asset = pack_asset_from_mesh("hero_bc7", &mesh, &[], &[], &materials, &textures, None)
        .expect("pack asset");

    let mut builder = MoldPackBuilder::new();
    builder.add_asset(asset);
    let count = builder
        .compress_textures_ktx2_bc7()
        .expect("compress ktx2 bc7");
    assert_eq!(count, 4);

    let bytes = builder.to_bytes().expect("serialize moldpack bc7");
    let header = MoldPack::inspect_header(&bytes).expect("inspect header");
    assert_ne!(header.flags & MOLDPAK_FLAG_COMPRESSED_TEXTURES, 0);

    let (_, decoded_textures) =
        MoldPack::from_bytes_with_compressed_textures(&bytes).expect("load compressed textures");
    assert_eq!(decoded_textures.len(), 4);

    let formats: BTreeMap<&str, PackTextureFormat> = decoded_textures
        .iter()
        .map(|t| (t.uri.as_str(), t.format))
        .collect();
    assert_eq!(formats["hero_albedo.png"], PackTextureFormat::Ktx2Bc7Srgb);
    assert_eq!(formats["hero_mr.png"], PackTextureFormat::Ktx2Bc7Unorm);
    assert_eq!(formats["hero_normal.png"], PackTextureFormat::Ktx2Bc5);
    assert_eq!(formats["hero_ao.png"], PackTextureFormat::Ktx2Bc4);

    // Verify wire tag backward-compatibility (0..=5).
    assert_eq!(
        PackTextureFormat::from_u8(0).unwrap(),
        PackTextureFormat::Png
    );
    assert_eq!(
        PackTextureFormat::from_u8(1).unwrap(),
        PackTextureFormat::Ktx2Bc1
    );
    assert_eq!(
        PackTextureFormat::from_u8(2).unwrap(),
        PackTextureFormat::Ktx2Bc4
    );
    assert_eq!(
        PackTextureFormat::from_u8(3).unwrap(),
        PackTextureFormat::Ktx2Bc5
    );
    assert_eq!(
        PackTextureFormat::from_u8(4).unwrap(),
        PackTextureFormat::Ktx2Bc7Unorm
    );
    assert_eq!(
        PackTextureFormat::from_u8(5).unwrap(),
        PackTextureFormat::Ktx2Bc7Srgb
    );
    assert_eq!(
        PackTextureFormat::from_u8(6).unwrap(),
        PackTextureFormat::Ktx2Etc2Unorm
    );
    assert_eq!(
        PackTextureFormat::from_u8(7).unwrap(),
        PackTextureFormat::Ktx2Etc2Srgb
    );
    assert!(PackTextureFormat::from_u8(8).is_err());
}
