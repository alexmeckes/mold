use mesh_model::game::export::{EmbeddedTextures, Material, TextureReference};
use mesh_model::game::{
    BcnFormat, Etc2Mode, TextureBlockFormat, VK_FORMAT_ETC2_R8G8B8_SRGB_BLOCK,
    VK_FORMAT_ETC2_R8G8B8_UNORM_BLOCK, compute_psnr_u8, decode_etc2_image_rgb,
    decode_etc2_image_rgba, encode_etc2_image_rgb, etc2_block_mode, extract_ktx2_level,
    inspect_ktx2, mip_level_count, write_ktx2_etc2,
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

fn make_smooth_gradient_rgb(width: u32, height: u32) -> Vec<u8> {
    let mut rgb = Vec::with_capacity((width * height * 3) as usize);
    for y in 0..height {
        let fy = y as f64 / (height - 1).max(1) as f64;
        for x in 0..width {
            let fx = x as f64 / (width - 1).max(1) as f64;
            let r = (182.0 + 48.0 * fx - 24.0 * fy + 5.0 * (fx * std::f64::consts::TAU).sin())
                .round()
                .clamp(0.0, 255.0) as u8;
            let g = (138.0 + 36.0 * fx - 18.0 * fy + 4.0 * (fy * std::f64::consts::TAU).cos())
                .round()
                .clamp(0.0, 255.0) as u8;
            let b = (108.0 + 44.0 * (1.0 - fx) + 22.0 * fy)
                .round()
                .clamp(0.0, 255.0) as u8;
            rgb.extend_from_slice(&[r, g, b]);
        }
    }
    rgb
}

fn make_sharp_trim_edges_rgb(width: u32, height: u32) -> Vec<u8> {
    let mut rgb = Vec::with_capacity((width * height * 3) as usize);
    for y in 0..height {
        for x in 0..width {
            // Crisp diagonal trim seam & bevel highlight between forged iron and warm gold trim:
            // exercises ETC2 T-mode and H-mode high-contrast palettes across diagonal 4x4 crossings.
            let diag = (x as i32 - y as i32).rem_euclid(16);
            let px = if diag < 5 {
                [238, 187, 68]
            } else if diag == 5 {
                [255, 221, 136]
            } else {
                [34, 51, 102]
            };
            rgb.extend_from_slice(&px);
        }
    }
    rgb
}

fn make_dual_modulated_edges_rgb(width: u32, height: u32) -> Vec<u8> {
    let mut rgb = Vec::with_capacity((width * height * 3) as usize);
    for y in 0..height {
        for x in 0..width {
            // Two high-contrast hues that EACH carry ±d brightness modulation -> ideal for H-mode!
            let diag = (x as i32 - y as i32).rem_euclid(8) < 4;
            let hi = ((x + y) & 1) == 0;
            let px = match (diag, hi) {
                (true, true) => [238, 170, 68],
                (true, false) => [204, 136, 34],
                (false, true) => [68, 119, 187],
                (false, false) => [34, 85, 153],
            };
            rgb.extend_from_slice(&px);
        }
    }
    rgb
}

fn make_differential_stone_rgb(width: u32, height: u32) -> Vec<u8> {
    let mut rgb = Vec::with_capacity((width * height * 3) as usize);
    for y in 0..height {
        for x in 0..width {
            // Subtle two-half ashlar stone block within 5-bit Differential delta range (-4..=3).
            let half = (x & 3) >= 2;
            let shade = ((y & 3) as i32 - 1) * 5;
            let base = if half {
                [164, 152, 136]
            } else {
                [142, 132, 118]
            };
            rgb.extend_from_slice(&[
                (base[0] + shade).clamp(0, 255) as u8,
                (base[1] + shade).clamp(0, 255) as u8,
                (base[2] + shade).clamp(0, 255) as u8,
            ]);
        }
    }
    rgb
}

fn make_two_half_shaded_rgb(width: u32, height: u32) -> Vec<u8> {
    let mut rgb = Vec::with_capacity((width * height * 3) as usize);
    for y in 0..height {
        for x in 0..width {
            // 2x4 vertical stone courses with subtle brightness variation (Individual/Differential).
            let half = (x & 3) >= 2;
            let shade = ((y & 3) as i32 - 1) * 6;
            let base = if half { [164, 152, 136] } else { [92, 86, 78] };
            rgb.extend_from_slice(&[
                (base[0] + shade).clamp(0, 255) as u8,
                (base[1] + shade).clamp(0, 255) as u8,
                (base[2] + shade).clamp(0, 255) as u8,
            ]);
        }
    }
    rgb
}

fn count_modes(blocks: &[u8]) -> BTreeMap<&'static str, usize> {
    let mut counts = BTreeMap::new();
    for blk in blocks.as_chunks::<8>().0 {
        let key = match etc2_block_mode(blk) {
            Etc2Mode::Individual => "individual",
            Etc2Mode::Differential => "differential",
            Etc2Mode::Planar => "planar",
            Etc2Mode::T => "t_mode",
            Etc2Mode::H => "h_mode",
        };
        *counts.entry(key).or_insert(0) += 1;
    }
    counts
}

#[test]
fn etc2_psnr_planar_smooth_gradients_and_th_sharp_edges() {
    let w = 128u32;
    let h = 128u32;

    // 1. Smooth gradient -> Planar mode should dominate and exceed 38 dB.
    let grad_rgb = make_smooth_gradient_rgb(w, h);
    let grad_etc2 = encode_etc2_image_rgb(w, h, &grad_rgb).expect("encode etc2 gradient");
    let grad_dec = decode_etc2_image_rgb(w, h, &grad_etc2).expect("decode etc2 gradient");
    let grad_psnr = compute_psnr_u8(&grad_rgb, &grad_dec).expect("grad psnr");
    let grad_modes = count_modes(&grad_etc2);
    println!("ETC2 smooth gradient ({w}x{h}): PSNR={grad_psnr:.2} dB, modes={grad_modes:?}");
    assert!(
        grad_psnr > 38.0,
        "ETC2 smooth gradient PSNR {grad_psnr:.2} dB must exceed 38 dB"
    );
    assert!(
        *grad_modes.get("planar").unwrap_or(&0) > 0,
        "expected Planar mode to be selected on smooth gradient"
    );

    // 2. Sharp trim edges -> T/H modes should kick in and exceed 34 dB.
    let edge_rgb = make_sharp_trim_edges_rgb(w, h);
    let edge_etc2 = encode_etc2_image_rgb(w, h, &edge_rgb).expect("encode etc2 sharp edges");
    let edge_dec = decode_etc2_image_rgb(w, h, &edge_etc2).expect("decode etc2 sharp edges");
    let edge_psnr = compute_psnr_u8(&edge_rgb, &edge_dec).expect("edge psnr");
    let edge_modes = count_modes(&edge_etc2);
    println!("ETC2 sharp trim edges ({w}x{h}): PSNR={edge_psnr:.2} dB, modes={edge_modes:?}");
    assert!(
        edge_psnr > 34.0,
        "ETC2 sharp edge PSNR {edge_psnr:.2} dB must exceed 34 dB"
    );
    let th_count =
        *edge_modes.get("t_mode").unwrap_or(&0) + *edge_modes.get("h_mode").unwrap_or(&0);
    assert!(
        th_count > 0,
        "expected T-mode or H-mode to be selected on sharp trim edges (modes={edge_modes:?})"
    );

    // 3. Dual-modulated high-contrast trim -> H-mode excels (> 38 dB).
    let h_rgb = make_dual_modulated_edges_rgb(w, h);
    let h_etc2 = encode_etc2_image_rgb(w, h, &h_rgb).expect("encode etc2 h-mode edges");
    let h_dec = decode_etc2_image_rgb(w, h, &h_etc2).expect("decode etc2 h-mode edges");
    let h_psnr = compute_psnr_u8(&h_rgb, &h_dec).expect("h psnr");
    let h_modes = count_modes(&h_etc2);
    println!("ETC2 dual-modulated edges ({w}x{h}): PSNR={h_psnr:.2} dB, modes={h_modes:?}");
    assert!(
        h_psnr > 38.0,
        "ETC2 H-mode dual-modulated PSNR {h_psnr:.2} dB must exceed 38 dB"
    );
    assert!(
        *h_modes.get("h_mode").unwrap_or(&0) > 0,
        "expected H-mode to be selected on dual-modulated high-contrast edges"
    );

    // 4. Subtle two-half ashlar stone -> Differential mode excels (> 40 dB).
    let diff_rgb = make_differential_stone_rgb(w, h);
    let diff_etc2 = encode_etc2_image_rgb(w, h, &diff_rgb).expect("encode etc2 differential");
    let diff_dec = decode_etc2_image_rgb(w, h, &diff_etc2).expect("decode etc2 differential");
    let diff_psnr = compute_psnr_u8(&diff_rgb, &diff_dec).expect("diff psnr");
    let diff_modes = count_modes(&diff_etc2);
    println!("ETC2 differential stone ({w}x{h}): PSNR={diff_psnr:.2} dB, modes={diff_modes:?}");
    assert!(
        diff_psnr > 40.0,
        "ETC2 differential stone PSNR {diff_psnr:.2} dB must exceed 40 dB"
    );
    assert!(
        *diff_modes.get("differential").unwrap_or(&0) > 0,
        "expected Differential mode on subtle two-half stone courses"
    );

    // 5. High-contrast two-half stone courses -> Individual mode cleanly handles wide subblock delta.
    let split_rgb = make_two_half_shaded_rgb(w, h);
    let split_etc2 = encode_etc2_image_rgb(w, h, &split_rgb).expect("encode etc2 shaded split");
    let split_dec = decode_etc2_image_rgb(w, h, &split_etc2).expect("decode etc2 shaded split");
    let split_psnr = compute_psnr_u8(&split_rgb, &split_dec).expect("split psnr");
    let split_modes = count_modes(&split_etc2);
    println!("ETC2 shaded split ({w}x{h}): PSNR={split_psnr:.2} dB, modes={split_modes:?}");
    assert!(
        split_psnr > 34.0,
        "ETC2 shaded split PSNR {split_psnr:.2} dB must exceed 34 dB"
    );
    assert!(
        *split_modes.get("individual").unwrap_or(&0) > 0,
        "expected Individual mode on wide-contrast two-half shaded blocks"
    );

    // 6. Bit-exact determinism check.
    let grad_repeat = encode_etc2_image_rgb(w, h, &grad_rgb).expect("encode etc2 repeat");
    assert_eq!(
        grad_etc2, grad_repeat,
        "ETC2 encoding must be bit-exact deterministic"
    );
}

#[test]
fn etc2_writes_valid_ktx2_container_and_full_mip_chain() {
    let w = 64u32;
    let h = 64u32;
    let rgb = make_smooth_gradient_rgb(w, h);
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for px in rgb.as_chunks::<3>().0 {
        rgba.extend_from_slice(&[px[0], px[1], px[2], 255]);
    }

    let ktx2_srgb = write_ktx2_etc2(w, h, &rgb, true, true).expect("write ktx2 etc2 srgb");
    let ktx2_from_rgba =
        write_ktx2_etc2(w, h, &rgba, true, true).expect("write ktx2 etc2 from rgba");
    assert_eq!(
        ktx2_srgb, ktx2_from_rgba,
        "write_ktx2_etc2 must produce identical bytes for RGB8 and opaque RGBA8 inputs"
    );

    let summary = inspect_ktx2(&ktx2_srgb).expect("inspect ktx2 etc2 srgb");
    assert_eq!(summary.vk_format, VK_FORMAT_ETC2_R8G8B8_SRGB_BLOCK);
    assert_eq!(
        TextureBlockFormat::Etc2RgbSrgb.vk_format(),
        VK_FORMAT_ETC2_R8G8B8_SRGB_BLOCK
    );
    assert_eq!(BcnFormat::Etc2RgbSrgb.bytes_per_block(), 8);
    assert_eq!(summary.pixel_width, w);
    assert_eq!(summary.pixel_height, h);
    assert_eq!(summary.level_count, mip_level_count(w, h));
    assert_eq!(summary.level_count, 7);

    // Verify Khronos Basic DFD colorModel == 160 (ETC2) and transferFunction == 2 (sRGB).
    let dfd_off = summary.dfd_byte_offset as usize;
    assert_eq!(
        ktx2_srgb[dfd_off + 12],
        160,
        "DFD colorModel must be ETC2 (160)"
    );
    assert_eq!(
        ktx2_srgb[dfd_off + 14],
        2,
        "DFD transferFunction must be sRGB (2)"
    );

    let lvl0 = extract_ktx2_level(&ktx2_srgb, 0).expect("extract level 0");
    let dec_rgba = decode_etc2_image_rgba(w, h, lvl0).expect("decode level 0 rgba");
    assert_eq!(dec_rgba.len(), (w * h * 4) as usize);
    assert!(dec_rgba.as_chunks::<4>().0.iter().all(|px| px[3] == 255));
    let dec_rgb = decode_etc2_image_rgb(w, h, lvl0).expect("decode level 0 rgb");
    let psnr = compute_psnr_u8(&rgb, &dec_rgb).expect("level 0 psnr");
    assert!(
        psnr > 38.0,
        "KTX2 ETC2 level 0 PSNR {psnr:.2} dB must exceed 38 dB"
    );

    let ktx2_unorm = write_ktx2_etc2(w, h, &rgb, false, false).expect("write ktx2 etc2 unorm");
    let summary_u = inspect_ktx2(&ktx2_unorm).expect("inspect ktx2 etc2 unorm");
    assert_eq!(summary_u.vk_format, VK_FORMAT_ETC2_R8G8B8_UNORM_BLOCK);
    assert_eq!(summary_u.level_count, 1);
    let dfd_u_off = summary_u.dfd_byte_offset as usize;
    assert_eq!(ktx2_unorm[dfd_u_off + 12], 160);
    assert_eq!(
        ktx2_unorm[dfd_u_off + 14],
        1,
        "DFD transferFunction must be LINEAR (1)"
    );
}

#[test]
fn moldpack_etc2_roundtrip_preserves_tags_and_vram_ratio() {
    let (_, mesh) = plan_and_evaluate(
        &PolyMesh::default(),
        &Operation::Primitive(Primitive::Box {
            size: [1.0, 1.0, 1.0],
        }),
    )
    .expect("box primitive");
    let w = 64u32;
    let h = 64u32;
    let grad_rgb = make_smooth_gradient_rgb(w, h);
    let mut grad_rgba = Vec::with_capacity((w * h * 4) as usize);
    for px in grad_rgb.as_chunks::<3>().0 {
        grad_rgba.extend_from_slice(&[px[0], px[1], px[2], 255]);
    }
    let albedo_png = encode_rgba_png(w, h, &grad_rgba);
    let mr_png = encode_rgba_png(w, h, &[0, 180, 40, 255].repeat((w * h) as usize));
    let normal_png = encode_rgba_png(w, h, &[128, 128, 255, 255].repeat((w * h) as usize));
    let ao_png = encode_rgba_png(w, h, &[220, 220, 220, 255].repeat((w * h) as usize));

    let mut textures = EmbeddedTextures::new();
    textures.insert("mobile_albedo.png".into(), albedo_png);
    textures.insert("mobile_mr.png".into(), mr_png);
    textures.insert("mobile_normal.png".into(), normal_png);
    textures.insert("mobile_ao.png".into(), ao_png);

    let mut materials = BTreeMap::new();
    materials.insert(
        0,
        Material {
            name: Some("mobile_stone".into()),
            base_color_texture: Some(TextureReference {
                uri: "mobile_albedo.png".into(),
                tex_coord: 0,
            }),
            metallic_roughness_texture: Some(TextureReference {
                uri: "mobile_mr.png".into(),
                tex_coord: 0,
            }),
            normal_texture: Some(TextureReference {
                uri: "mobile_normal.png".into(),
                tex_coord: 0,
            }),
            occlusion_texture: Some(TextureReference {
                uri: "mobile_ao.png".into(),
                tex_coord: 0,
            }),
            ..Default::default()
        },
    );

    let asset = pack_asset_from_mesh("mobile_prop", &mesh, &[], &[], &materials, &textures, None)
        .expect("pack asset");

    let mut builder = MoldPackBuilder::new();
    builder.add_asset(asset);
    let count = builder
        .compress_textures_ktx2_etc2()
        .expect("compress ktx2 etc2");
    assert_eq!(count, 4);

    let bytes = builder.to_bytes().expect("serialize moldpack etc2");
    let header = MoldPack::inspect_header(&bytes).expect("inspect header");
    assert_ne!(header.flags & MOLDPAK_FLAG_COMPRESSED_TEXTURES, 0);

    let (_, decoded_textures) =
        MoldPack::from_bytes_with_compressed_textures(&bytes).expect("load compressed textures");
    assert_eq!(decoded_textures.len(), 4);

    let formats: BTreeMap<&str, PackTextureFormat> = decoded_textures
        .iter()
        .map(|t| (t.uri.as_str(), t.format))
        .collect();
    assert_eq!(
        formats["mobile_albedo.png"],
        PackTextureFormat::Ktx2Etc2Srgb
    );
    assert_eq!(formats["mobile_mr.png"], PackTextureFormat::Ktx2Etc2Unorm);
    assert_eq!(
        formats["mobile_normal.png"],
        PackTextureFormat::Ktx2Etc2Unorm
    );
    assert_eq!(formats["mobile_ao.png"], PackTextureFormat::Ktx2Etc2Unorm);

    // 64x64 RGBA8 = 16,384 B (level 0); ETC2 RGB8 = 2,048 B (8x vs RGBA8, 6x vs RGB8).
    let albedo_rec = decoded_textures
        .iter()
        .find(|t| t.uri == "mobile_albedo.png")
        .unwrap();
    let ratio = albedo_rec.uncompressed_rgba8_vram_bytes() as f64
        / albedo_rec.compressed_vram_bytes().max(1) as f64;
    println!(
        "MOLDPAK1 ETC2 VRAM: uncompressed={} B, compressed={} B ({ratio:.2}x reduction vs RGBA8)",
        albedo_rec.uncompressed_rgba8_vram_bytes(),
        albedo_rec.compressed_vram_bytes()
    );
    assert!(
        ratio >= 6.0,
        "ETC2 VRAM reduction vs RGBA8 ({ratio:.2}x) must be >= 6x"
    );

    // Backward-compatible wire tags 0..=7.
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
