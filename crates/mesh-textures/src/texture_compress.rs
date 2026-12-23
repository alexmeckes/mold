//! Pure-safe-Rust GPU block texture compression (BC1 / BC4 / BC5 / BC7), mipmap chain
//! generation, KTX2 binary container writer/verifier, and CPU decoders for quality
//! verification.
//!
//! All encoders are `#![forbid(unsafe_code)]`, zero-dependency, deterministic, and
//! `wasm32`-compatible.

pub use crate::bc7::{
    bc7_block_mode, decode_bc7_block, decode_bc7_image_rgba, encode_bc7_block,
    encode_bc7_image_rgb, encode_bc7_image_rgba,
};
pub use crate::etc2::{
    Etc2Mode, decode_etc2_block, decode_etc2_image_rgb, decode_etc2_image_rgba, encode_etc2_block,
    encode_etc2_h_mode, encode_etc2_image_rgb, encode_etc2_image_rgba, encode_etc2_indiv_or_diff,
    encode_etc2_planar, encode_etc2_t_mode, etc2_block_mode,
};
use crate::{TextureError, invalid};
use serde::{Deserialize, Serialize};

/// Khronos KTX2 12-byte magic identifier (`\xABKTX 20\xBB\r\n\x1A\n`).
pub const KTX2_IDENTIFIER: [u8; 12] = [
    0xAB, 0x4B, 0x54, 0x58, 0x20, 0x32, 0x30, 0xBB, 0x0D, 0x0A, 0x1A, 0x0A,
];

/// Vulkan `VkFormat` constants written into the KTX2 header.
pub const VK_FORMAT_BC1_RGB_UNORM_BLOCK: u32 = 131;
pub const VK_FORMAT_BC1_RGB_SRGB_BLOCK: u32 = 132;
pub const VK_FORMAT_BC4_UNORM_BLOCK: u32 = 139;
pub const VK_FORMAT_BC5_UNORM_BLOCK: u32 = 141;
pub const VK_FORMAT_BC7_UNORM_BLOCK: u32 = 145;
pub const VK_FORMAT_BC7_SRGB_BLOCK: u32 = 146;
pub const VK_FORMAT_ETC2_R8G8B8_UNORM_BLOCK: u32 = 147;
pub const VK_FORMAT_ETC2_R8G8B8_SRGB_BLOCK: u32 = 148;

/// Supported GPU block-compression formats (BCn + ETC2) for KTX2 packaging.
#[derive(
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Serialize,
    Deserialize,
    schemars::JsonSchema,
)]
pub enum BcnFormat {
    Bc1RgbUnorm,
    Bc1RgbSrgb,
    Bc4Unorm,
    Bc5Unorm,
    Bc7RgbaUnorm,
    Bc7RgbaSrgb,
    Etc2RgbUnorm,
    Etc2RgbSrgb,
}

/// Alias for [`BcnFormat`] reflecting both desktop BCn and mobile ETC2 block formats.
pub type TextureBlockFormat = BcnFormat;

impl BcnFormat {
    /// Vulkan `VkFormat` enum value written into the KTX2 header.
    pub const fn vk_format(self) -> u32 {
        match self {
            Self::Bc1RgbUnorm => VK_FORMAT_BC1_RGB_UNORM_BLOCK,
            Self::Bc1RgbSrgb => VK_FORMAT_BC1_RGB_SRGB_BLOCK,
            Self::Bc4Unorm => VK_FORMAT_BC4_UNORM_BLOCK,
            Self::Bc5Unorm => VK_FORMAT_BC5_UNORM_BLOCK,
            Self::Bc7RgbaUnorm => VK_FORMAT_BC7_UNORM_BLOCK,
            Self::Bc7RgbaSrgb => VK_FORMAT_BC7_SRGB_BLOCK,
            Self::Etc2RgbUnorm => VK_FORMAT_ETC2_R8G8B8_UNORM_BLOCK,
            Self::Etc2RgbSrgb => VK_FORMAT_ETC2_R8G8B8_SRGB_BLOCK,
        }
    }

    /// Bytes per 4×4 compressed block (`8` for BC1/BC4/ETC2, `16` for BC5/BC7).
    pub const fn bytes_per_block(self) -> usize {
        match self {
            Self::Bc1RgbUnorm
            | Self::Bc1RgbSrgb
            | Self::Bc4Unorm
            | Self::Etc2RgbUnorm
            | Self::Etc2RgbSrgb => 8,
            Self::Bc5Unorm | Self::Bc7RgbaUnorm | Self::Bc7RgbaSrgb => 16,
        }
    }
}

/// Single mipmap level image buffer (interleaved RGBA8, RGB8, RG8, or R8).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MipLevel {
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
}

/// Decoded KTX2 header and level-index summary returned by [`inspect_ktx2`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Ktx2LevelInfo {
    pub level: usize,
    pub width: u32,
    pub height: u32,
    pub byte_offset: u64,
    pub byte_length: u64,
    pub uncompressed_byte_length: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Ktx2Summary {
    pub vk_format: u32,
    pub type_size: u32,
    pub pixel_width: u32,
    pub pixel_height: u32,
    pub level_count: u32,
    pub dfd_byte_offset: u32,
    pub dfd_byte_length: u32,
    pub total_bytes: usize,
    pub levels: Vec<Ktx2LevelInfo>,
}

/// Computes the expected full mipmap count (`floor(log2(max(w, h))) + 1`).
pub fn mip_level_count(width: u32, height: u32) -> u32 {
    let m = width.max(height);
    if m == 0 {
        0
    } else {
        u32::BITS - m.leading_zeros()
    }
}

/// Generates a deterministic 2×2 box-filtered mipmap chain down to `1×1` for an RGBA8 image.
pub fn generate_mipmaps_rgba(
    width: u32,
    height: u32,
    rgba: &[u8],
) -> Result<Vec<MipLevel>, TextureError> {
    generate_mipmaps_channels(width, height, rgba, 4)
}

/// Generates a deterministic 2×2 box-filtered mipmap chain down to `1×1` for an RGB8 image.
pub fn generate_mipmaps_rgb(
    width: u32,
    height: u32,
    rgb: &[u8],
) -> Result<Vec<MipLevel>, TextureError> {
    generate_mipmaps_channels(width, height, rgb, 3)
}

/// Generates a deterministic 2×2 box-filtered mipmap chain down to `1×1` for a grayscale R8 image.
pub fn generate_mipmaps_gray(
    width: u32,
    height: u32,
    gray: &[u8],
) -> Result<Vec<MipLevel>, TextureError> {
    generate_mipmaps_channels(width, height, gray, 1)
}

/// Generates a deterministic 2×2 box-filtered mipmap chain down to `1×1` for a 2-channel RG8 image.
pub fn generate_mipmaps_rg(
    width: u32,
    height: u32,
    rg: &[u8],
) -> Result<Vec<MipLevel>, TextureError> {
    generate_mipmaps_channels(width, height, rg, 2)
}

fn generate_mipmaps_channels(
    width: u32,
    height: u32,
    data: &[u8],
    channels: usize,
) -> Result<Vec<MipLevel>, TextureError> {
    if width == 0 || height == 0 {
        return Err(invalid(
            "mipmap generation requires nonzero width and height",
        ));
    }
    let expected = (width as usize)
        .checked_mul(height as usize)
        .and_then(|n| n.checked_mul(channels))
        .ok_or_else(|| invalid("image dimensions overflow buffer length"))?;
    if data.len() != expected {
        return Err(invalid(format!(
            "mipmap input length {} does not match {}x{}x{}",
            data.len(),
            width,
            height,
            channels
        )));
    }

    let mut levels = Vec::with_capacity(mip_level_count(width, height) as usize);
    levels.push(MipLevel {
        width,
        height,
        data: data.to_vec(),
    });

    while let Some(prev) = levels.last() {
        if prev.width == 1 && prev.height == 1 {
            break;
        }
        let nw = (prev.width / 2).max(1);
        let nh = (prev.height / 2).max(1);
        let pw = prev.width as usize;
        let ph = prev.height as usize;
        let mut next = vec![0u8; (nw as usize) * (nh as usize) * channels];
        for y in 0..nh as usize {
            let y0 = (y * 2).min(ph - 1);
            let y1 = (y * 2 + 1).min(ph - 1);
            for x in 0..nw as usize {
                let x0 = (x * 2).min(pw - 1);
                let x1 = (x * 2 + 1).min(pw - 1);
                let i00 = (y0 * pw + x0) * channels;
                let i10 = (y0 * pw + x1) * channels;
                let i01 = (y1 * pw + x0) * channels;
                let i11 = (y1 * pw + x1) * channels;
                let dst = (y * (nw as usize) + x) * channels;
                for c in 0..channels {
                    let sum = u32::from(prev.data[i00 + c])
                        + u32::from(prev.data[i10 + c])
                        + u32::from(prev.data[i01 + c])
                        + u32::from(prev.data[i11 + c]);
                    next[dst + c] = ((sum + 2) >> 2) as u8;
                }
            }
        }
        levels.push(MipLevel {
            width: nw,
            height: nh,
            data: next,
        });
    }
    Ok(levels)
}

// ============================================================================
// BC4 (Single-channel R8 -> 8 bytes per 4x4 block)
// ============================================================================

#[inline]
fn bc4_palette(a0: u8, a1: u8) -> [u8; 8] {
    let f0 = u32::from(a0);
    let f1 = u32::from(a1);
    if a0 > a1 {
        [
            a0,
            a1,
            ((6 * f0 + f1 + 3) / 7) as u8,
            ((5 * f0 + 2 * f1 + 3) / 7) as u8,
            ((4 * f0 + 3 * f1 + 3) / 7) as u8,
            ((3 * f0 + 4 * f1 + 3) / 7) as u8,
            ((2 * f0 + 5 * f1 + 3) / 7) as u8,
            ((f0 + 6 * f1 + 3) / 7) as u8,
        ]
    } else {
        [
            a0,
            a1,
            ((4 * f0 + f1 + 2) / 5) as u8,
            ((3 * f0 + 2 * f1 + 2) / 5) as u8,
            ((2 * f0 + 3 * f1 + 2) / 5) as u8,
            ((f0 + 4 * f1 + 2) / 5) as u8,
            0,
            255,
        ]
    }
}

fn eval_bc4_candidate(pixels: &[u8; 16], a0: u8, a1: u8) -> (u64, u64) {
    let pal = bc4_palette(a0, a1);
    let mut packed_idx = 0u64;
    let mut err_sum = 0u64;
    for (i, &px) in pixels.iter().enumerate() {
        let mut best_k = 0u64;
        let mut best_d = u32::MAX;
        for (k, &pv) in pal.iter().enumerate() {
            let d = px.abs_diff(pv) as u32;
            let d2 = d * d;
            if d2 < best_d {
                best_d = d2;
                best_k = k as u64;
                if d2 == 0 {
                    break;
                }
            }
        }
        err_sum += u64::from(best_d);
        packed_idx |= best_k << (i * 3);
    }
    (err_sum, packed_idx)
}

/// Encodes a single 4×4 grayscale block into an 8-byte BC4 block.
pub fn encode_bc4_block(pixels: &[u8; 16]) -> [u8; 8] {
    let mut min_v = 255u8;
    let mut max_v = 0u8;
    let mut inner_min = 255u8;
    let mut inner_max = 0u8;
    let mut has_extreme = false;
    for &p in pixels {
        min_v = min_v.min(p);
        max_v = max_v.max(p);
        if p == 0 || p == 255 {
            has_extreme = true;
        } else {
            inner_min = inner_min.min(p);
            inner_max = inner_max.max(p);
        }
    }

    if min_v == max_v {
        return [max_v, min_v, 0, 0, 0, 0, 0, 0];
    }

    // Mode 1: 8-value linear ramp (a0 > a1).
    let (mut best_err, mut best_idx) = eval_bc4_candidate(pixels, max_v, min_v);
    let mut best_a0 = max_v;
    let mut best_a1 = min_v;

    // Mode 2: 6-value ramp + explicit 0 & 255 (a0 <= a1) when block mixes extremes with tight interior.
    if has_extreme && inner_min <= inner_max {
        let (err6, idx6) = eval_bc4_candidate(pixels, inner_min, inner_max);
        if err6 < best_err {
            best_err = err6;
            best_idx = idx6;
            best_a0 = inner_min;
            best_a1 = inner_max;
        }
    }
    let _ = best_err;

    let idx_bytes = best_idx.to_le_bytes();
    [
        best_a0,
        best_a1,
        idx_bytes[0],
        idx_bytes[1],
        idx_bytes[2],
        idx_bytes[3],
        idx_bytes[4],
        idx_bytes[5],
    ]
}

/// Decodes an 8-byte BC4 block into 16 grayscale pixels (row-major 4×4).
pub fn decode_bc4_block(block: &[u8; 8]) -> [u8; 16] {
    let pal = bc4_palette(block[0], block[1]);
    let mut idx_bytes = [0u8; 8];
    idx_bytes[..6].copy_from_slice(&block[2..8]);
    let bits = u64::from_le_bytes(idx_bytes);
    let mut out = [0u8; 16];
    for (i, dst) in out.iter_mut().enumerate() {
        let k = ((bits >> (i * 3)) & 0x7) as usize;
        *dst = pal[k];
    }
    out
}

/// Encodes a single-channel R8 image into packed BC4 blocks (8 bytes per 4×4 block).
pub fn encode_bc4_image(width: u32, height: u32, gray: &[u8]) -> Result<Vec<u8>, TextureError> {
    if width == 0 || height == 0 {
        return Err(invalid("BC4 encoding requires nonzero dimensions"));
    }
    let w = width as usize;
    let h = height as usize;
    if gray.len() != w * h {
        return Err(invalid("BC4 input length does not match width * height"));
    }
    let bx_count = w.div_ceil(4);
    let by_count = h.div_ceil(4);
    let mut out = Vec::with_capacity(bx_count * by_count * 8);
    for by in 0..by_count {
        for bx in 0..bx_count {
            let mut block = [0u8; 16];
            for py in 0..4 {
                let sy = (by * 4 + py).min(h - 1);
                for px in 0..4 {
                    let sx = (bx * 4 + px).min(w - 1);
                    block[py * 4 + px] = gray[sy * w + sx];
                }
            }
            out.extend_from_slice(&encode_bc4_block(&block));
        }
    }
    Ok(out)
}

/// Decodes packed BC4 blocks into a single-channel R8 image.
pub fn decode_bc4_image(width: u32, height: u32, bc4: &[u8]) -> Result<Vec<u8>, TextureError> {
    if width == 0 || height == 0 {
        return Err(invalid("BC4 decoding requires nonzero dimensions"));
    }
    let w = width as usize;
    let h = height as usize;
    let bx_count = w.div_ceil(4);
    let by_count = h.div_ceil(4);
    if bc4.len() != bx_count * by_count * 8 {
        return Err(invalid(
            "BC4 byte length does not match expected block count",
        ));
    }
    let mut out = vec![0u8; w * h];
    for by in 0..by_count {
        for bx in 0..bx_count {
            let off = (by * bx_count + bx) * 8;
            let mut blk = [0u8; 8];
            blk.copy_from_slice(&bc4[off..off + 8]);
            let pixels = decode_bc4_block(&blk);
            for py in 0..4 {
                let dy = by * 4 + py;
                if dy >= h {
                    continue;
                }
                for px in 0..4 {
                    let dx = bx * 4 + px;
                    if dx >= w {
                        continue;
                    }
                    out[dy * w + dx] = pixels[py * 4 + px];
                }
            }
        }
    }
    Ok(out)
}

// ============================================================================
// BC5 (Dual-channel RG8 -> 16 bytes per 4x4 block; ideal for tangent normals)
// ============================================================================

/// Encodes a 2-channel RG8 image into packed BC5 blocks (16 bytes per 4×4 block).
pub fn encode_bc5_image(width: u32, height: u32, rg: &[u8]) -> Result<Vec<u8>, TextureError> {
    if width == 0 || height == 0 {
        return Err(invalid("BC5 encoding requires nonzero dimensions"));
    }
    let w = width as usize;
    let h = height as usize;
    if rg.len() != w * h * 2 {
        return Err(invalid(
            "BC5 input length does not match width * height * 2",
        ));
    }
    let bx_count = w.div_ceil(4);
    let by_count = h.div_ceil(4);
    let mut out = Vec::with_capacity(bx_count * by_count * 16);
    for by in 0..by_count {
        for bx in 0..bx_count {
            let mut r_blk = [0u8; 16];
            let mut g_blk = [0u8; 16];
            for py in 0..4 {
                let sy = (by * 4 + py).min(h - 1);
                for px in 0..4 {
                    let sx = (bx * 4 + px).min(w - 1);
                    let idx = (sy * w + sx) * 2;
                    r_blk[py * 4 + px] = rg[idx];
                    g_blk[py * 4 + px] = rg[idx + 1];
                }
            }
            out.extend_from_slice(&encode_bc4_block(&r_blk));
            out.extend_from_slice(&encode_bc4_block(&g_blk));
        }
    }
    Ok(out)
}

/// Decodes packed BC5 blocks into an interleaved 2-channel RG8 image.
pub fn decode_bc5_image(width: u32, height: u32, bc5: &[u8]) -> Result<Vec<u8>, TextureError> {
    if width == 0 || height == 0 {
        return Err(invalid("BC5 decoding requires nonzero dimensions"));
    }
    let w = width as usize;
    let h = height as usize;
    let bx_count = w.div_ceil(4);
    let by_count = h.div_ceil(4);
    if bc5.len() != bx_count * by_count * 16 {
        return Err(invalid(
            "BC5 byte length does not match expected block count",
        ));
    }
    let mut out = vec![0u8; w * h * 2];
    for by in 0..by_count {
        for bx in 0..bx_count {
            let off = (by * bx_count + bx) * 16;
            let mut r_enc = [0u8; 8];
            let mut g_enc = [0u8; 8];
            r_enc.copy_from_slice(&bc5[off..off + 8]);
            g_enc.copy_from_slice(&bc5[off + 8..off + 16]);
            let r_px = decode_bc4_block(&r_enc);
            let g_px = decode_bc4_block(&g_enc);
            for py in 0..4 {
                let dy = by * 4 + py;
                if dy >= h {
                    continue;
                }
                for px in 0..4 {
                    let dx = bx * 4 + px;
                    if dx >= w {
                        continue;
                    }
                    let dst = (dy * w + dx) * 2;
                    out[dst] = r_px[py * 4 + px];
                    out[dst + 1] = g_px[py * 4 + px];
                }
            }
        }
    }
    Ok(out)
}

/// Extracts the RG channels from an RGB8 tangent-space normal map into a 2-channel RG8 buffer.
pub fn rgb_to_rg(rgb: &[u8]) -> Result<Vec<u8>, TextureError> {
    if !rgb.len().is_multiple_of(3) {
        return Err(invalid("rgb_to_rg input length must be a multiple of 3"));
    }
    let mut rg = Vec::with_capacity((rgb.len() / 3) * 2);
    for px in rgb.as_chunks::<3>().0 {
        rg.push(px[0]);
        rg.push(px[1]);
    }
    Ok(rg)
}

// ============================================================================
// BC1 (DXT1 RGB -> 8 bytes per 4x4 block)
// ============================================================================

#[inline]
fn pack_rgb565(r: u8, g: u8, b: u8) -> u16 {
    let r5 = ((u32::from(r) * 31 + 127) / 255) as u16;
    let g6 = ((u32::from(g) * 63 + 127) / 255) as u16;
    let b5 = ((u32::from(b) * 31 + 127) / 255) as u16;
    (r5 << 11) | (g6 << 5) | b5
}

#[inline]
fn unpack_rgb565(c: u16) -> [u8; 3] {
    let r5 = ((c >> 11) & 0x1F) as u8;
    let g6 = ((c >> 5) & 0x3F) as u8;
    let b5 = (c & 0x1F) as u8;
    [
        (r5 << 3) | (r5 >> 2),
        (g6 << 2) | (g6 >> 4),
        (b5 << 3) | (b5 >> 2),
    ]
}

#[inline]
fn bc1_palette(c0: u16, c1: u16) -> [[u8; 3]; 4] {
    let p0 = unpack_rgb565(c0);
    let p1 = unpack_rgb565(c1);
    if c0 > c1 {
        let p2 = [
            ((2 * u32::from(p0[0]) + u32::from(p1[0]) + 1) / 3) as u8,
            ((2 * u32::from(p0[1]) + u32::from(p1[1]) + 1) / 3) as u8,
            ((2 * u32::from(p0[2]) + u32::from(p1[2]) + 1) / 3) as u8,
        ];
        let p3 = [
            ((u32::from(p0[0]) + 2 * u32::from(p1[0]) + 1) / 3) as u8,
            ((u32::from(p0[1]) + 2 * u32::from(p1[1]) + 1) / 3) as u8,
            ((u32::from(p0[2]) + 2 * u32::from(p1[2]) + 1) / 3) as u8,
        ];
        [p0, p1, p2, p3]
    } else {
        let p2 = [
            ((u32::from(p0[0]) + u32::from(p1[0])) >> 1) as u8,
            ((u32::from(p0[1]) + u32::from(p1[1])) >> 1) as u8,
            ((u32::from(p0[2]) + u32::from(p1[2])) >> 1) as u8,
        ];
        [p0, p1, p2, [0, 0, 0]]
    }
}

fn eval_bc1_candidate(pixels: &[[u8; 3]; 16], c0: u16, c1: u16) -> (u64, u32) {
    let pal = bc1_palette(c0, c1);
    let count = if c0 > c1 { 4 } else { 3 };
    let mut packed = 0u32;
    let mut err_sum = 0u64;
    for (i, px) in pixels.iter().enumerate() {
        let mut best_k = 0u32;
        let mut best_d = u32::MAX;
        for (k, pv) in pal.iter().enumerate().take(count) {
            let dr = i32::from(px[0]) - i32::from(pv[0]);
            let dg = i32::from(px[1]) - i32::from(pv[1]);
            let db = i32::from(px[2]) - i32::from(pv[2]);
            let d = (dr * dr + dg * dg + db * db) as u32;
            if d < best_d {
                best_d = d;
                best_k = k as u32;
                if d == 0 {
                    break;
                }
            }
        }
        err_sum += u64::from(best_d);
        packed |= best_k << (i * 2);
    }
    (err_sum, packed)
}

/// Least-squares refinement of BC1 RGB endpoints given fixed 2-bit quantization indices.
fn refine_bc1_endpoints(pixels: &[[u8; 3]; 16], indices: u32) -> Option<(u16, u16)> {
    const WEIGHTS: [f64; 4] = [0.0, 1.0, 1.0 / 3.0, 2.0 / 3.0];
    let mut aa = 0.0_f64;
    let mut ab = 0.0_f64;
    let mut bb = 0.0_f64;
    let mut ra = [0.0_f64; 3];
    let mut rb = [0.0_f64; 3];

    for (i, px) in pixels.iter().enumerate() {
        let k = ((indices >> (i * 2)) & 0x3) as usize;
        let b = WEIGHTS[k];
        let a = 1.0 - b;
        aa += a * a;
        ab += a * b;
        bb += b * b;
        for c in 0..3 {
            let v = f64::from(px[c]);
            ra[c] += a * v;
            rb[c] += b * v;
        }
    }

    let det = aa * bb - ab * ab;
    if !det.is_finite() || det.abs() <= 1e-6 {
        return None;
    }
    let inv_det = 1.0 / det;
    let mut e0 = [0u8; 3];
    let mut e1 = [0u8; 3];
    for c in 0..3 {
        let x0 = ((bb * ra[c] - ab * rb[c]) * inv_det).clamp(0.0, 255.0);
        let x1 = ((-ab * ra[c] + aa * rb[c]) * inv_det).clamp(0.0, 255.0);
        e0[c] = x0.round() as u8;
        e1[c] = x1.round() as u8;
    }
    let mut c0 = pack_rgb565(e0[0], e0[1], e0[2]);
    let mut c1 = pack_rgb565(e1[0], e1[1], e1[2]);
    if c0 < c1 {
        std::mem::swap(&mut c0, &mut c1);
    }
    Some((c0, c1))
}

/// Encodes a single 4×4 RGB8 block into an 8-byte BC1 (DXT1) block using PCA principal-axis
/// endpoint selection plus least-squares endpoint refinement.
pub fn encode_bc1_block(pixels: &[[u8; 3]; 16]) -> [u8; 8] {
    let mut min_c = [255u8; 3];
    let mut max_c = [0u8; 3];
    let mut mean = [0.0_f64; 3];
    for px in pixels {
        for c in 0..3 {
            min_c[c] = min_c[c].min(px[c]);
            max_c[c] = max_c[c].max(px[c]);
            mean[c] += f64::from(px[c]);
        }
    }
    if min_c == max_c {
        let c0 = pack_rgb565(min_c[0], min_c[1], min_c[2]);
        let b0 = c0.to_le_bytes();
        return [b0[0], b0[1], b0[0], b0[1], 0, 0, 0, 0];
    }
    for m in &mut mean {
        *m /= 16.0;
    }

    // Build 3x3 color covariance matrix and extract dominant axis via deterministic power iteration.
    let mut cov = [[0.0_f64; 3]; 3];
    for px in pixels {
        let d = [
            f64::from(px[0]) - mean[0],
            f64::from(px[1]) - mean[1],
            f64::from(px[2]) - mean[2],
        ];
        for i in 0..3 {
            for j in 0..3 {
                cov[i][j] += d[i] * d[j];
            }
        }
    }
    let mut axis = [
        f64::from(max_c[0] - min_c[0]),
        f64::from(max_c[1] - min_c[1]),
        f64::from(max_c[2] - min_c[2]),
    ];
    for _ in 0..8 {
        let next = [
            cov[0][0] * axis[0] + cov[0][1] * axis[1] + cov[0][2] * axis[2],
            cov[1][0] * axis[0] + cov[1][1] * axis[1] + cov[1][2] * axis[2],
            cov[2][0] * axis[0] + cov[2][1] * axis[1] + cov[2][2] * axis[2],
        ];
        let len = (next[0] * next[0] + next[1] * next[1] + next[2] * next[2]).sqrt();
        if len > 1e-12 && len.is_finite() {
            axis = [next[0] / len, next[1] / len, next[2] / len];
        } else {
            break;
        }
    }

    // Project pixels onto principal axis to pick extreme endpoints.
    let mut min_proj = f64::INFINITY;
    let mut max_proj = f64::NEG_INFINITY;
    let mut min_px = pixels[0];
    let mut max_px = pixels[0];
    for &px in pixels {
        let proj = (f64::from(px[0]) - mean[0]) * axis[0]
            + (f64::from(px[1]) - mean[1]) * axis[1]
            + (f64::from(px[2]) - mean[2]) * axis[2];
        if proj < min_proj {
            min_proj = proj;
            min_px = px;
        }
        if proj > max_proj {
            max_proj = proj;
            max_px = px;
        }
    }

    let mut c0 = pack_rgb565(max_px[0], max_px[1], max_px[2]);
    let mut c1 = pack_rgb565(min_px[0], min_px[1], min_px[2]);
    if c0 < c1 {
        std::mem::swap(&mut c0, &mut c1);
    }
    let (mut best_err, mut best_idx) = eval_bc1_candidate(pixels, c0, c1);

    // Also evaluate AABB-inset endpoints as a deterministic fallback candidate.
    let inset_c0 = pack_rgb565(max_c[0], max_c[1], max_c[2]);
    let inset_c1 = pack_rgb565(min_c[0], min_c[1], min_c[2]);
    let (hi_bb, lo_bb) = if inset_c0 >= inset_c1 {
        (inset_c0, inset_c1)
    } else {
        (inset_c1, inset_c0)
    };
    let (bb_err, bb_idx) = eval_bc1_candidate(pixels, hi_bb, lo_bb);
    if bb_err < best_err {
        best_err = bb_err;
        best_idx = bb_idx;
        c0 = hi_bb;
        c1 = lo_bb;
    }

    // Two least-squares refinement passes when in 4-color mode (c0 > c1).
    for _ in 0..2 {
        if c0 <= c1 {
            break;
        }
        let Some((rc0, rc1)) = refine_bc1_endpoints(pixels, best_idx) else {
            break;
        };
        if rc0 == c0 && rc1 == c1 {
            break;
        }
        let (r_err, r_idx) = eval_bc1_candidate(pixels, rc0, rc1);
        if r_err < best_err {
            best_err = r_err;
            best_idx = r_idx;
            c0 = rc0;
            c1 = rc1;
        } else {
            break;
        }
    }
    let _ = best_err;

    let b0 = c0.to_le_bytes();
    let b1 = c1.to_le_bytes();
    let bi = best_idx.to_le_bytes();
    [b0[0], b0[1], b1[0], b1[1], bi[0], bi[1], bi[2], bi[3]]
}

/// Decodes an 8-byte BC1 block into 16 RGB8 pixels (row-major 4×4).
pub fn decode_bc1_block(block: &[u8; 8]) -> [[u8; 3]; 16] {
    let c0 = u16::from_le_bytes([block[0], block[1]]);
    let c1 = u16::from_le_bytes([block[2], block[3]]);
    let indices = u32::from_le_bytes([block[4], block[5], block[6], block[7]]);
    let pal = bc1_palette(c0, c1);
    let mut out = [[0u8; 3]; 16];
    for (i, dst) in out.iter_mut().enumerate() {
        let k = ((indices >> (i * 2)) & 0x3) as usize;
        *dst = pal[k];
    }
    out
}

/// Encodes an RGB8 image into packed BC1 blocks (8 bytes per 4×4 block).
pub fn encode_bc1_image(width: u32, height: u32, rgb: &[u8]) -> Result<Vec<u8>, TextureError> {
    if width == 0 || height == 0 {
        return Err(invalid("BC1 encoding requires nonzero dimensions"));
    }
    let w = width as usize;
    let h = height as usize;
    if rgb.len() != w * h * 3 {
        return Err(invalid(
            "BC1 input length does not match width * height * 3",
        ));
    }
    let bx_count = w.div_ceil(4);
    let by_count = h.div_ceil(4);
    let mut out = Vec::with_capacity(bx_count * by_count * 8);
    for by in 0..by_count {
        for bx in 0..bx_count {
            let mut block = [[0u8; 3]; 16];
            for py in 0..4 {
                let sy = (by * 4 + py).min(h - 1);
                for px in 0..4 {
                    let sx = (bx * 4 + px).min(w - 1);
                    let idx = (sy * w + sx) * 3;
                    block[py * 4 + px] = [rgb[idx], rgb[idx + 1], rgb[idx + 2]];
                }
            }
            out.extend_from_slice(&encode_bc1_block(&block));
        }
    }
    Ok(out)
}

/// Encodes an RGBA8 image into packed BC1 RGB blocks (dropping alpha).
pub fn encode_bc1_image_rgba(
    width: u32,
    height: u32,
    rgba: &[u8],
) -> Result<Vec<u8>, TextureError> {
    let w = width as usize;
    let h = height as usize;
    if width == 0 || height == 0 || rgba.len() != w * h * 4 {
        return Err(invalid(
            "BC1 RGBA input length does not match width * height * 4",
        ));
    }
    let mut rgb = Vec::with_capacity(w * h * 3);
    for px in rgba.as_chunks::<4>().0 {
        rgb.extend_from_slice(&px[..3]);
    }
    encode_bc1_image(width, height, &rgb)
}

/// Decodes packed BC1 blocks into an interleaved RGB8 image.
pub fn decode_bc1_image(width: u32, height: u32, bc1: &[u8]) -> Result<Vec<u8>, TextureError> {
    if width == 0 || height == 0 {
        return Err(invalid("BC1 decoding requires nonzero dimensions"));
    }
    let w = width as usize;
    let h = height as usize;
    let bx_count = w.div_ceil(4);
    let by_count = h.div_ceil(4);
    if bc1.len() != bx_count * by_count * 8 {
        return Err(invalid(
            "BC1 byte length does not match expected block count",
        ));
    }
    let mut out = vec![0u8; w * h * 3];
    for by in 0..by_count {
        for bx in 0..bx_count {
            let off = (by * bx_count + bx) * 8;
            let mut blk = [0u8; 8];
            blk.copy_from_slice(&bc1[off..off + 8]);
            let pixels = decode_bc1_block(&blk);
            for py in 0..4 {
                let dy = by * 4 + py;
                if dy >= h {
                    continue;
                }
                for px in 0..4 {
                    let dx = bx * 4 + px;
                    if dx >= w {
                        continue;
                    }
                    let dst = (dy * w + dx) * 3;
                    out[dst..dst + 3].copy_from_slice(&pixels[py * 4 + px]);
                }
            }
        }
    }
    Ok(out)
}

// ============================================================================
// KTX2 Container Writer & Verifier
// ============================================================================

/// Builds a minimal Khronos Basic Data Format Descriptor (DFD) for BC1/BC4/BC5/BC7/ETC2.
fn build_ktx2_dfd(vk_format: u32) -> Vec<u8> {
    // Khronos DFD ColorModel values:
    // BC1A = 128, BC4 = 131, BC5 = 132, BC7 = 134, ETC2 = 160.
    // TransferFunction: LINEAR = 1, SRGB = 2.
    let (color_model, transfer_fn, block_bytes, samples): (u8, u8, u8, Vec<(u16, u8, u8)>) =
        match vk_format {
            VK_FORMAT_BC1_RGB_SRGB_BLOCK => (128, 2, 8, vec![(0, 63, 0)]),
            VK_FORMAT_BC1_RGB_UNORM_BLOCK => (128, 1, 8, vec![(0, 63, 0)]),
            VK_FORMAT_BC4_UNORM_BLOCK => (131, 1, 8, vec![(0, 63, 0)]),
            VK_FORMAT_BC5_UNORM_BLOCK => (132, 1, 16, vec![(0, 63, 0), (64, 63, 1)]),
            VK_FORMAT_BC7_SRGB_BLOCK => (134, 2, 16, vec![(0, 127, 0)]),
            VK_FORMAT_BC7_UNORM_BLOCK => (134, 1, 16, vec![(0, 127, 0)]),
            VK_FORMAT_ETC2_R8G8B8_SRGB_BLOCK => (160, 2, 8, vec![(0, 63, 2)]),
            VK_FORMAT_ETC2_R8G8B8_UNORM_BLOCK => (160, 1, 8, vec![(0, 63, 2)]),
            _ => (128, 1, 8, vec![(0, 63, 0)]),
        };

    let desc_block_size: u16 = 24 + (samples.len() as u16) * 16;
    let total_size: u32 = 4 + u32::from(desc_block_size);
    let mut dfd = Vec::with_capacity(total_size as usize);

    // DFD totalSize (4 bytes)
    dfd.extend_from_slice(&total_size.to_le_bytes());
    // Basic DFD header (24 bytes):
    // vendorId=0 (17 bits) | descriptorType=0 (15 bits)
    dfd.extend_from_slice(&0u32.to_le_bytes());
    // versionNumber=2 (16 bits) | descriptorBlockSize (16 bits)
    dfd.extend_from_slice(&2u16.to_le_bytes());
    dfd.extend_from_slice(&desc_block_size.to_le_bytes());
    // colorModel, colorPrimaries (BT709=1), transferFunction, flags (0)
    dfd.push(color_model);
    dfd.push(1);
    dfd.push(transfer_fn);
    dfd.push(0);
    // texelBlockDimension[4] = (4-1, 4-1, 1-1, 1-1)
    dfd.extend_from_slice(&[3, 3, 0, 0]);
    // bytesPlane[8]
    dfd.extend_from_slice(&[block_bytes, 0, 0, 0, 0, 0, 0, 0]);

    // Sample information blocks (16 bytes each)
    for (bit_offset, bit_length, channel_type) in samples {
        dfd.extend_from_slice(&bit_offset.to_le_bytes());
        dfd.push(bit_length);
        dfd.push(channel_type);
        // samplePosition[4] = 0
        dfd.extend_from_slice(&[0, 0, 0, 0]);
        // sampleLower = 0, sampleUpper = u32::MAX (UNORM)
        dfd.extend_from_slice(&0u32.to_le_bytes());
        dfd.extend_from_slice(&u32::MAX.to_le_bytes());
    }

    dfd
}

fn write_ktx2_container(
    width: u32,
    height: u32,
    vk_format: u32,
    block_bytes: usize,
    mip_payloads: &[Vec<u8>],
) -> Result<Vec<u8>, TextureError> {
    if width == 0 || height == 0 || mip_payloads.is_empty() {
        return Err(invalid(
            "KTX2 requires nonzero dimensions and >= 1 mip level",
        ));
    }
    let level_count = mip_payloads.len();
    let dfd = build_ktx2_dfd(vk_format);
    let align = block_bytes.max(4);

    let header_bytes = 80usize;
    let level_index_bytes = level_count * 24;
    let dfd_offset = header_bytes + level_index_bytes;
    let dfd_len = dfd.len();

    // KTX2 stores mip levels smallest-to-largest in file body, aligned to lcm(block_bytes, 4).
    let mut cursor = dfd_offset + dfd_len;
    let mut offsets = vec![0u64; level_count];
    for lvl in (0..level_count).rev() {
        let rem = cursor % align;
        if rem != 0 {
            cursor += align - rem;
        }
        offsets[lvl] = cursor as u64;
        cursor += mip_payloads[lvl].len();
    }

    let mut out = Vec::with_capacity(cursor);
    // 80-byte KTX2 header
    out.extend_from_slice(&KTX2_IDENTIFIER);
    out.extend_from_slice(&vk_format.to_le_bytes());
    out.extend_from_slice(&1u32.to_le_bytes()); // typeSize = 1 for block-compressed formats
    out.extend_from_slice(&width.to_le_bytes());
    out.extend_from_slice(&height.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes()); // pixelDepth
    out.extend_from_slice(&0u32.to_le_bytes()); // layerCount
    out.extend_from_slice(&1u32.to_le_bytes()); // faceCount
    out.extend_from_slice(&(level_count as u32).to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes()); // supercompressionScheme = None
    out.extend_from_slice(&(dfd_offset as u32).to_le_bytes());
    out.extend_from_slice(&(dfd_len as u32).to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes()); // kvdByteOffset
    out.extend_from_slice(&0u32.to_le_bytes()); // kvdByteLength
    out.extend_from_slice(&0u64.to_le_bytes()); // sgdByteOffset
    out.extend_from_slice(&0u64.to_le_bytes()); // sgdByteLength

    // Level index: level 0 (largest) .. level N-1 (smallest)
    for lvl in 0..level_count {
        let len = mip_payloads[lvl].len() as u64;
        out.extend_from_slice(&offsets[lvl].to_le_bytes());
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&len.to_le_bytes());
    }

    // DFD
    out.extend_from_slice(&dfd);

    // Mip payloads (smallest to largest)
    for lvl in (0..level_count).rev() {
        let target_off = offsets[lvl] as usize;
        if out.len() < target_off {
            out.resize(target_off, 0);
        }
        out.extend_from_slice(&mip_payloads[lvl]);
    }
    Ok(out)
}

/// Encodes an RGB8 image (+ optional full mipmap chain) into a valid BC1 KTX2 container.
pub fn write_ktx2_bc1(
    width: u32,
    height: u32,
    rgb: &[u8],
    generate_mips: bool,
    srgb: bool,
) -> Result<Vec<u8>, TextureError> {
    let mips = if generate_mips {
        generate_mipmaps_rgb(width, height, rgb)?
    } else {
        if width == 0 || height == 0 || rgb.len() != (width as usize) * (height as usize) * 3 {
            return Err(invalid("write_ktx2_bc1 input dimensions/length mismatch"));
        }
        vec![MipLevel {
            width,
            height,
            data: rgb.to_vec(),
        }]
    };
    let mut payloads = Vec::with_capacity(mips.len());
    for mip in &mips {
        payloads.push(encode_bc1_image(mip.width, mip.height, &mip.data)?);
    }
    let vk_format = if srgb {
        VK_FORMAT_BC1_RGB_SRGB_BLOCK
    } else {
        VK_FORMAT_BC1_RGB_UNORM_BLOCK
    };
    write_ktx2_container(width, height, vk_format, 8, &payloads)
}

/// Encodes a single-channel R8 image (+ optional full mipmap chain) into a valid BC4 KTX2 container.
pub fn write_ktx2_bc4(
    width: u32,
    height: u32,
    gray: &[u8],
    generate_mips: bool,
) -> Result<Vec<u8>, TextureError> {
    let mips = if generate_mips {
        generate_mipmaps_gray(width, height, gray)?
    } else {
        if width == 0 || height == 0 || gray.len() != (width as usize) * (height as usize) {
            return Err(invalid("write_ktx2_bc4 input dimensions/length mismatch"));
        }
        vec![MipLevel {
            width,
            height,
            data: gray.to_vec(),
        }]
    };
    let mut payloads = Vec::with_capacity(mips.len());
    for mip in &mips {
        payloads.push(encode_bc4_image(mip.width, mip.height, &mip.data)?);
    }
    write_ktx2_container(width, height, VK_FORMAT_BC4_UNORM_BLOCK, 8, &payloads)
}

/// Encodes a 2-channel RG8 image (+ optional full mipmap chain) into a valid BC5 KTX2 container.
pub fn write_ktx2_bc5(
    width: u32,
    height: u32,
    rg: &[u8],
    generate_mips: bool,
) -> Result<Vec<u8>, TextureError> {
    let mips = if generate_mips {
        generate_mipmaps_rg(width, height, rg)?
    } else {
        if width == 0 || height == 0 || rg.len() != (width as usize) * (height as usize) * 2 {
            return Err(invalid("write_ktx2_bc5 input dimensions/length mismatch"));
        }
        vec![MipLevel {
            width,
            height,
            data: rg.to_vec(),
        }]
    };
    let mut payloads = Vec::with_capacity(mips.len());
    for mip in &mips {
        payloads.push(encode_bc5_image(mip.width, mip.height, &mip.data)?);
    }
    write_ktx2_container(width, height, VK_FORMAT_BC5_UNORM_BLOCK, 16, &payloads)
}

/// Encodes an RGBA8 image (+ optional full mipmap chain) into a valid BC7 KTX2 container.
pub fn write_ktx2_bc7(
    width: u32,
    height: u32,
    rgba: &[u8],
    generate_mips: bool,
    srgb: bool,
) -> Result<Vec<u8>, TextureError> {
    let mips = if generate_mips {
        generate_mipmaps_rgba(width, height, rgba)?
    } else {
        let expected = (width as usize)
            .checked_mul(height as usize)
            .and_then(|n| n.checked_mul(4))
            .ok_or_else(|| invalid("write_ktx2_bc7 dimensions overflow"))?;
        if width == 0 || height == 0 || rgba.len() != expected {
            return Err(invalid("write_ktx2_bc7 input dimensions/length mismatch"));
        }
        vec![MipLevel {
            width,
            height,
            data: rgba.to_vec(),
        }]
    };
    let mut payloads = Vec::with_capacity(mips.len());
    for mip in &mips {
        payloads.push(encode_bc7_image_rgba(mip.width, mip.height, &mip.data)?);
    }
    let vk_format = if srgb {
        VK_FORMAT_BC7_SRGB_BLOCK
    } else {
        VK_FORMAT_BC7_UNORM_BLOCK
    };
    write_ktx2_container(width, height, vk_format, 16, &payloads)
}

/// Encodes an RGB8 (`w*h*3`) or RGBA8 (`w*h*4`, dropping alpha) image (+ optional full mipmap
/// chain) into a valid Khronos ETC2 RGB8 KTX2 container (`6×` VRAM compression vs RGBA8).
pub fn write_ktx2_etc2(
    width: u32,
    height: u32,
    rgb_or_rgba: &[u8],
    generate_mips: bool,
    srgb: bool,
) -> Result<Vec<u8>, TextureError> {
    if width == 0 || height == 0 {
        return Err(invalid("write_ktx2_etc2 requires nonzero dimensions"));
    }
    let pixel_count = (width as usize)
        .checked_mul(height as usize)
        .ok_or_else(|| invalid("write_ktx2_etc2 dimensions overflow"))?;
    let expected_rgb = pixel_count
        .checked_mul(3)
        .ok_or_else(|| invalid("write_ktx2_etc2 RGB length overflow"))?;
    let expected_rgba = pixel_count
        .checked_mul(4)
        .ok_or_else(|| invalid("write_ktx2_etc2 RGBA length overflow"))?;

    let rgb_owned: Vec<u8>;
    let rgb: &[u8] = if rgb_or_rgba.len() == expected_rgb {
        rgb_or_rgba
    } else if rgb_or_rgba.len() == expected_rgba {
        let mut tmp = Vec::with_capacity(expected_rgb);
        for px in rgb_or_rgba.as_chunks::<4>().0 {
            tmp.extend_from_slice(&px[..3]);
        }
        rgb_owned = tmp;
        &rgb_owned
    } else {
        return Err(invalid(format!(
            "write_ktx2_etc2 input length {} does not match {}x{}x3 ({expected_rgb}) or x4 ({expected_rgba})",
            rgb_or_rgba.len(),
            width,
            height
        )));
    };

    let mips = if generate_mips {
        generate_mipmaps_rgb(width, height, rgb)?
    } else {
        vec![MipLevel {
            width,
            height,
            data: rgb.to_vec(),
        }]
    };
    let mut payloads = Vec::with_capacity(mips.len());
    for mip in &mips {
        payloads.push(encode_etc2_image_rgb(mip.width, mip.height, &mip.data)?);
    }
    let vk_format = if srgb {
        VK_FORMAT_ETC2_R8G8B8_SRGB_BLOCK
    } else {
        VK_FORMAT_ETC2_R8G8B8_UNORM_BLOCK
    };
    write_ktx2_container(width, height, vk_format, 8, &payloads)
}

#[inline]
fn read_u32_le(bytes: &[u8], off: usize) -> Result<u32, TextureError> {
    let slice: [u8; 4] = bytes
        .get(off..off + 4)
        .ok_or_else(|| invalid("truncated KTX2 header"))?
        .try_into()
        .map_err(|_| invalid("truncated KTX2 u32"))?;
    Ok(u32::from_le_bytes(slice))
}

#[inline]
fn read_u64_le(bytes: &[u8], off: usize) -> Result<u64, TextureError> {
    let slice: [u8; 8] = bytes
        .get(off..off + 8)
        .ok_or_else(|| invalid("truncated KTX2 level index"))?
        .try_into()
        .map_err(|_| invalid("truncated KTX2 u64"))?;
    Ok(u64::from_le_bytes(slice))
}

/// Validates a KTX2 binary container and returns its header and mip level index summary.
pub fn inspect_ktx2(bytes: &[u8]) -> Result<Ktx2Summary, TextureError> {
    if bytes.len() < 80 {
        return Err(invalid("KTX2 buffer shorter than 80-byte header"));
    }
    if bytes[..12] != KTX2_IDENTIFIER {
        return Err(invalid("invalid KTX2 magic identifier"));
    }
    let vk_format = read_u32_le(bytes, 12)?;
    let type_size = read_u32_le(bytes, 16)?;
    let pixel_width = read_u32_le(bytes, 20)?;
    let pixel_height = read_u32_le(bytes, 24)?;
    let level_count = read_u32_le(bytes, 40)?.max(1);
    let dfd_byte_offset = read_u32_le(bytes, 48)?;
    let dfd_byte_length = read_u32_le(bytes, 52)?;

    if pixel_width == 0 || pixel_height == 0 {
        return Err(invalid("KTX2 pixel dimensions must be nonzero"));
    }
    let index_end = 80usize
        .checked_add((level_count as usize) * 24)
        .ok_or_else(|| invalid("KTX2 level_count overflow"))?;
    if bytes.len() < index_end {
        return Err(invalid("truncated KTX2 level index"));
    }
    let dfd_end = (dfd_byte_offset as usize)
        .checked_add(dfd_byte_length as usize)
        .ok_or_else(|| invalid("KTX2 DFD bounds overflow"))?;
    if dfd_byte_length < 28 || dfd_end > bytes.len() {
        return Err(invalid("invalid KTX2 DFD bounds"));
    }

    let mut levels = Vec::with_capacity(level_count as usize);
    for lvl in 0..level_count as usize {
        let off = 80 + lvl * 24;
        let byte_offset = read_u64_le(bytes, off)?;
        let byte_length = read_u64_le(bytes, off + 8)?;
        let uncompressed_byte_length = read_u64_le(bytes, off + 16)?;
        let end = (byte_offset as usize)
            .checked_add(byte_length as usize)
            .ok_or_else(|| invalid("KTX2 mip level bounds overflow"))?;
        if end > bytes.len() {
            return Err(invalid("KTX2 mip level extends past EOF"));
        }
        let w = (pixel_width >> lvl).max(1);
        let h = (pixel_height >> lvl).max(1);
        levels.push(Ktx2LevelInfo {
            level: lvl,
            width: w,
            height: h,
            byte_offset,
            byte_length,
            uncompressed_byte_length,
        });
    }

    Ok(Ktx2Summary {
        vk_format,
        type_size,
        pixel_width,
        pixel_height,
        level_count,
        dfd_byte_offset,
        dfd_byte_length,
        total_bytes: bytes.len(),
        levels,
    })
}

/// Extracts the raw compressed bytes of mip level `level` from a validated KTX2 container.
pub fn extract_ktx2_level(bytes: &[u8], level: usize) -> Result<&[u8], TextureError> {
    let summary = inspect_ktx2(bytes)?;
    let info = summary
        .levels
        .get(level)
        .ok_or_else(|| invalid("requested KTX2 mip level out of range"))?;
    let start = info.byte_offset as usize;
    let end = start + info.byte_length as usize;
    Ok(&bytes[start..end])
}

/// Computes Peak Signal-to-Noise Ratio (PSNR in dB) between two equal-length 8-bit buffers.
/// Returns `f64::INFINITY` when images are bit-exact identical.
pub fn compute_psnr_u8(original: &[u8], decoded: &[u8]) -> Result<f64, TextureError> {
    if original.len() != decoded.len() || original.is_empty() {
        return Err(invalid(
            "compute_psnr_u8 requires nonempty equal-length buffers",
        ));
    }
    let mut mse = 0.0_f64;
    for (&a, &b) in original.iter().zip(decoded) {
        let d = f64::from(a) - f64::from(b);
        mse += d * d;
    }
    mse /= original.len() as f64;
    if mse <= 0.0 {
        return Ok(f64::INFINITY);
    }
    Ok(10.0 * ((255.0 * 255.0) / mse).log10())
}

/// Computes Root Mean Square Error (RMSE in 0..=255) between two equal-length 8-bit buffers.
pub fn compute_rmse_u8(original: &[u8], decoded: &[u8]) -> Result<f64, TextureError> {
    if original.len() != decoded.len() || original.is_empty() {
        return Err(invalid(
            "compute_rmse_u8 requires nonempty equal-length buffers",
        ));
    }
    let mut mse = 0.0_f64;
    for (&a, &b) in original.iter().zip(decoded) {
        let d = f64::from(a) - f64::from(b);
        mse += d * d;
    }
    Ok((mse / original.len() as f64).sqrt())
}
