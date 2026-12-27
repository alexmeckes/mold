//! Stylized Character PBR Material Synthesis, Cross-Subtool Contact AO,
//! Geometric Curvature Edge-Highlight Baking & Emissive Maps (Mold Phase 28).
//!
//! Provides native character-focused stylized materials (HeroPlate, Chainmail,
//! WovenCloth, SunTabard, LayeredFur, StitchedLeather, AgedBone, StylizedFace,
//! SkullFace, GnollFace, RunedObsidian, EmissiveCrystal), cross-subtool raytraced
//! contact ambient occlusion, and 3D mesh curvature baking into both AO textures
//! and `COLOR_0` vertex colors.

use super::export::{EmbeddedTextures, Material, TextureReference};
use super::*;
use std::collections::BTreeMap;
use std::f32::consts::{PI, TAU};

#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum TrimEdgeMode {
    #[default]
    Border,
    None,
    BottomOnly,
    TopOnly,
    TopBottom,
    OpenCoat,
}

#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum CharacterMaterialStyle {
    #[default]
    HeroPlate,
    Chainmail,
    WovenCloth,
    SunTabard,
    LayeredFur,
    StitchedLeather,
    AgedBone,
    StylizedSkin,
    StylizedEye,
    StylizedFace,
    SkullFace,
    GnollFace,
    RunedObsidian,
    EmissiveCrystal,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CharacterMaterialOptions {
    #[serde(default)]
    pub style: CharacterMaterialStyle,
    #[serde(default = "default_char_base")]
    pub base_color: [f32; 3],
    #[serde(default)]
    pub secondary_color: Option<[f32; 3]>,
    #[serde(default)]
    pub trim_color: Option<[f32; 3]>,
    #[serde(default)]
    pub trim_edges: TrimEdgeMode,
    #[serde(default = "default_trim_width")]
    pub trim_width: f32,
    #[serde(default)]
    pub emissive_color: Option<[f32; 3]>,
    #[serde(default = "default_metal")]
    pub metallic: f32,
    #[serde(default = "default_rough")]
    pub roughness: f32,
    #[serde(default = "default_res")]
    pub resolution: u32,
    #[serde(default = "default_seed")]
    pub seed: u32,
    #[serde(default)]
    pub rust_amount: f32,
    #[serde(default)]
    pub double_sided: bool,
    #[serde(default)]
    pub hood_shadow: bool,
    #[serde(default)]
    pub stubble: bool,
    /// Phase 32: Optional path to a hand-painted PNG texture (up to 1024px) imported into
    /// Mold's character PBR pipeline with auto-synthesized relief normal & metallic-roughness
    /// maps plus baked 3D cross-subtool Contact AO!
    #[serde(default)]
    pub custom_albedo_path: Option<String>,
    #[serde(default = "default_uv_tile")]
    pub uv_tile: [f32; 2],
    #[serde(default)]
    pub uv_offset: [f32; 2],
    #[serde(default = "default_white_tint")]
    pub color_tint: [f32; 3],
    #[serde(default = "default_relief_strength")]
    pub relief_strength: f32,
}

fn default_uv_tile() -> [f32; 2] {
    [1.0, 1.0]
}
fn default_white_tint() -> [f32; 3] {
    [1.0, 1.0, 1.0]
}
fn default_relief_strength() -> f32 {
    2.6
}

fn default_trim_width() -> f32 {
    0.055
}

fn default_char_base() -> [f32; 3] {
    [0.58, 0.44, 0.30]
}
fn default_metal() -> f32 {
    0.72
}
fn default_rough() -> f32 {
    0.38
}
fn default_res() -> u32 {
    256
}
fn default_seed() -> u32 {
    42
}

impl Default for CharacterMaterialOptions {
    fn default() -> Self {
        Self {
            style: CharacterMaterialStyle::HeroPlate,
            base_color: default_char_base(),
            secondary_color: None,
            trim_color: None,
            trim_edges: TrimEdgeMode::Border,
            trim_width: default_trim_width(),
            emissive_color: None,
            metallic: default_metal(),
            roughness: default_rough(),
            resolution: default_res(),
            seed: default_seed(),
            rust_amount: 0.0,
            double_sided: false,
            hood_shadow: false,
            stubble: false,
            custom_albedo_path: None,
            uv_tile: default_uv_tile(),
            uv_offset: [0.0, 0.0],
            color_tint: default_white_tint(),
            relief_strength: default_relief_strength(),
        }
    }
}

pub struct CharacterPbrOutput {
    pub material: Material,
    pub embedded: EmbeddedTextures,
}

// ---------------------------------------------------------------------------
// Fast Deterministic Value Noise, FBM & PNG Encoding (Zero Unsafe)
// ---------------------------------------------------------------------------

#[inline]
fn hash2(x: i32, y: i32, seed: u32) -> f32 {
    let mut n = (x as u32)
        .wrapping_mul(374_761_393)
        .wrapping_add((y as u32).wrapping_mul(668_265_263))
        .wrapping_add(seed.wrapping_mul(1_442_695_041));
    n = (n ^ (n >> 13)).wrapping_mul(1_274_126_177);
    n ^= n >> 16;
    (n & 0x00ff_ffff) as f32 / 16_777_215.0
}

fn value_noise(u: f32, v: f32, freq: f32, seed: u32) -> f32 {
    let fx = u * freq;
    let fy = v * freq;
    let ix = fx.floor() as i32;
    let iy = fy.floor() as i32;
    let tx = fx - ix as f32;
    let ty = fy - iy as f32;
    let sx = tx * tx * (3.0 - 2.0 * tx);
    let sy = ty * ty * (3.0 - 2.0 * ty);
    let period = (freq.round() as i32).max(2);
    let wrap = |a: i32| a.rem_euclid(period);
    let v00 = hash2(wrap(ix), wrap(iy), seed);
    let v10 = hash2(wrap(ix + 1), wrap(iy), seed);
    let v01 = hash2(wrap(ix), wrap(iy + 1), seed);
    let v11 = hash2(wrap(ix + 1), wrap(iy + 1), seed);
    let top = v00 + (v10 - v00) * sx;
    let bot = v01 + (v11 - v01) * sx;
    top + (bot - top) * sy
}

fn fbm(u: f32, v: f32, base_freq: f32, octaves: u32, seed: u32) -> f32 {
    let mut sum = 0.0f32;
    let mut amp = 0.55f32;
    let mut freq = base_freq;
    let mut norm = 0.0f32;
    for i in 0..octaves {
        sum += amp * value_noise(u, v, freq, seed.wrapping_add(i * 97));
        norm += amp;
        amp *= 0.5;
        freq *= 2.0;
    }
    sum / norm.max(1e-6)
}

/// Phase 31: Anisotropic hand-painted directional brushwork FBM (Blizzard stylized painterly feel).
fn brush_fbm(u: f32, v: f32, seed: u32) -> f32 {
    let broad = fbm(u, v, 4.0, 3, seed);
    let strokes_v = fbm(u * 2.2, v * 0.55, 8.0, 2, seed.wrapping_add(53));
    let strokes_d = fbm(
        (u + v * 0.35).rem_euclid(1.0) * 1.6,
        (v - u * 0.2).rem_euclid(1.0) * 0.8,
        10.0,
        2,
        seed.wrapping_add(131),
    );
    (0.46 * broad + 0.34 * strokes_v + 0.20 * strokes_d).clamp(0.0, 1.0)
}

fn encode_rgb_png(w: u32, h: u32, rgb: &[u8]) -> Result<Vec<u8>, ModelError> {
    let mut buf = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut buf, w, h);
        enc.set_color(png::ColorType::Rgb);
        enc.set_depth(png::BitDepth::Eight);
        let mut writer = enc
            .write_header()
            .map_err(|e| invalid(format!("png header failed: {e}")))?;
        writer
            .write_image_data(rgb)
            .map_err(|e| invalid(format!("png write failed: {e}")))?;
    }
    Ok(buf)
}

fn height_to_normal_rgb(w: usize, h: usize, height: &[f32], strength: f32) -> Vec<u8> {
    let mut out = vec![0u8; w * h * 3];
    for y in 0..h {
        let ym = (y + h - 1) % h;
        let yp = (y + 1) % h;
        for x in 0..w {
            let xm = (x + w - 1) % w;
            let xp = (x + 1) % w;
            let gx = (height[y * w + xp] - height[y * w + xm]) * 0.5 * strength;
            let gy = (height[yp * w + x] - height[ym * w + x]) * 0.5 * strength;
            let nx = -gx;
            let ny = -gy;
            let nz = 1.0f32;
            let inv = 1.0 / (nx * nx + ny * ny + nz * nz).sqrt();
            let o = (y * w + x) * 3;
            out[o] = ((nx * inv * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0) as u8;
            out[o + 1] = ((ny * inv * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0) as u8;
            out[o + 2] = ((nz * inv * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0) as u8;
        }
    }
    out
}

#[inline]
fn lerp3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    let t = t.clamp(0.0, 1.0);
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

#[inline]
fn scale3(a: [f32; 3], s: f32) -> [f32; 3] {
    [a[0] * s, a[1] * s, a[2] * s]
}

fn decode_png_rgb_file(path: &str) -> Result<(usize, usize, Vec<u8>), ModelError> {
    let bytes = std::fs::read(path)
        .map_err(|e| invalid(format!("read custom_albedo_path {path:?}: {e}")))?;
    let mut decoder = png::Decoder::new(std::io::Cursor::new(&bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder
        .read_info()
        .map_err(|e| invalid(format!("decode png header {path:?}: {e}")))?;
    let mut buf = vec![0u8; reader.output_buffer_size().unwrap_or(1024 * 1024 * 4)];
    let info = reader
        .next_frame(&mut buf)
        .map_err(|e| invalid(format!("decode png frame {path:?}: {e}")))?;
    let w = info.width as usize;
    let h = info.height as usize;
    let mut rgb = vec![0u8; w * h * 3];
    match info.color_type {
        png::ColorType::Rgb => {
            rgb.copy_from_slice(&buf[..w * h * 3]);
        }
        png::ColorType::Rgba => {
            for i in 0..(w * h) {
                rgb[i * 3] = buf[i * 4];
                rgb[i * 3 + 1] = buf[i * 4 + 1];
                rgb[i * 3 + 2] = buf[i * 4 + 2];
            }
        }
        png::ColorType::Grayscale => {
            for i in 0..(w * h) {
                let g = buf[i];
                rgb[i * 3] = g;
                rgb[i * 3 + 1] = g;
                rgb[i * 3 + 2] = g;
            }
        }
        png::ColorType::GrayscaleAlpha => {
            for i in 0..(w * h) {
                let g = buf[i * 2];
                rgb[i * 3] = g;
                rgb[i * 3 + 1] = g;
                rgb[i * 3 + 2] = g;
            }
        }
        other => {
            return Err(invalid(format!(
                "unsupported custom png color type {other:?}"
            )));
        }
    }
    Ok((w, h, rgb))
}

fn sample_rgb_bilinear(w: usize, h: usize, rgb: &[u8], u: f32, v: f32) -> [f32; 3] {
    let fx = u.rem_euclid(1.0) * (w as f32);
    let fy = v.rem_euclid(1.0) * (h as f32);
    let x0 = (fx.floor() as usize) % w;
    let y0 = (fy.floor() as usize) % h;
    let x1 = (x0 + 1) % w;
    let y1 = (y0 + 1) % h;
    let tx = fx - fx.floor();
    let ty = fy - fy.floor();
    let px = |x: usize, y: usize| -> [f32; 3] {
        let o = (y * w + x) * 3;
        [
            rgb[o] as f32 / 255.0,
            rgb[o + 1] as f32 / 255.0,
            rgb[o + 2] as f32 / 255.0,
        ]
    };
    let c00 = px(x0, y0);
    let c10 = px(x1, y0);
    let c01 = px(x0, y1);
    let c11 = px(x1, y1);
    let top = lerp3(c00, c10, tx);
    let bot = lerp3(c01, c11, tx);
    lerp3(top, bot, ty)
}

pub fn synthesize_character_pbr(
    mat_name: &str,
    opts: &CharacterMaterialOptions,
) -> Result<CharacterPbrOutput, ModelError> {
    let res = opts.resolution.clamp(64, 1024) as usize;
    let mut albedo = vec![0u8; res * res * 3];
    let mut mr = vec![0u8; res * res * 3];
    let mut height = vec![0.5f32; res * res];
    let mut emissive = vec![0u8; res * res * 3];
    let mut has_emissive = false;

    if let Some(ref custom_path) = opts.custom_albedo_path {
        let (sw, sh, src_rgb) = decode_png_rgb_file(custom_path)?;
        let tile_u = opts.uv_tile[0].max(0.05);
        let tile_v = opts.uv_tile[1].max(0.05);
        let off_u = opts.uv_offset[0];
        let off_v = opts.uv_offset[1];
        let tint = opts.color_tint;

        for y in 0..res {
            let v = y as f32 / (res - 1).max(1) as f32;
            let top_grad = (1.06 - 0.16 * v).clamp(0.88, 1.06);
            for x in 0..res {
                let u = x as f32 / (res - 1).max(1) as f32;
                let idx = y * res + x;
                let o = idx * 3;
                let sampled =
                    sample_rgb_bilinear(sw, sh, &src_rgb, u * tile_u + off_u, v * tile_v + off_v);
                let mut col = [
                    (sampled[0] * tint[0] * top_grad).clamp(0.0, 1.0),
                    (sampled[1] * tint[1] * top_grad).clamp(0.0, 1.0),
                    (sampled[2] * tint[2] * top_grad).clamp(0.0, 1.0),
                ];
                let luma = (0.299 * col[0] + 0.587 * col[1] + 0.114 * col[2]).clamp(0.0, 1.0);
                let mut hval = luma;
                let mut m = (opts.metallic * (0.68 + 0.42 * luma)).clamp(0.0, 1.0);
                let mut r = (opts.roughness + 0.24 * (0.52 - luma)).clamp(0.10, 0.96);

                // Optional crisp metallic/embroidered border trim composited cleanly on top!
                if let Some(tr) = opts.trim_color {
                    let tw = opts.trim_width.clamp(0.015, 0.16);
                    let bd = u.min(1.0 - u).min(v).min(1.0 - v);
                    let in_trim = match opts.trim_edges {
                        TrimEdgeMode::None => false,
                        TrimEdgeMode::BottomOnly => v > 1.0 - tw,
                        TrimEdgeMode::TopOnly => v < tw,
                        TrimEdgeMode::TopBottom => v > 1.0 - tw || v < tw,
                        TrimEdgeMode::OpenCoat => {
                            v > 1.0 - tw || u < tw * 0.72 || u > 1.0 - tw * 0.72
                        }
                        TrimEdgeMode::Border => bd < tw,
                    };
                    let in_groove = !in_trim
                        && match opts.trim_edges {
                            TrimEdgeMode::None => false,
                            TrimEdgeMode::BottomOnly => v > 1.0 - tw - 0.018,
                            TrimEdgeMode::TopOnly => v < tw + 0.018,
                            TrimEdgeMode::TopBottom => v > 1.0 - tw - 0.018 || v < tw + 0.018,
                            TrimEdgeMode::OpenCoat => {
                                v > 1.0 - tw - 0.018
                                    || u < tw * 0.72 + 0.016
                                    || u > 1.0 - tw * 0.72 - 0.016
                            }
                            TrimEdgeMode::Border => bd < tw + 0.020,
                        };
                    if in_trim {
                        let sheen = (0.78 + 0.36 * luma).clamp(0.65, 1.25);
                        col = [
                            (tr[0] * sheen).clamp(0.0, 1.0),
                            (tr[1] * sheen).clamp(0.0, 1.0),
                            (tr[2] * sheen).clamp(0.0, 1.0),
                        ];
                        m = (opts.metallic + 0.14).clamp(0.30, 0.96);
                        r = (opts.roughness - 0.10).clamp(0.12, 0.72);
                        hval = (hval + 0.28).min(1.0);
                    } else if in_groove {
                        col = scale3(col, 0.48);
                        hval = (hval - 0.25).max(0.0);
                    }
                }

                albedo[o] = (col[0] * 255.0) as u8;
                albedo[o + 1] = (col[1] * 255.0) as u8;
                albedo[o + 2] = (col[2] * 255.0) as u8;
                mr[o] = 255;
                mr[o + 1] = (r * 255.0) as u8;
                mr[o + 2] = (m * 255.0) as u8;
                height[idx] = hval;
            }
        }

        let normal_rgb =
            height_to_normal_rgb(res, res, &height, opts.relief_strength.clamp(0.2, 8.0));
        let mut embedded = EmbeddedTextures::new();
        let uri_albedo = format!("{mat_name}_albedo.png");
        let uri_mr = format!("{mat_name}_mr.png");
        let uri_nrm = format!("{mat_name}_normal.png");
        embedded.insert(
            uri_albedo.clone(),
            encode_rgb_png(res as u32, res as u32, &albedo)?,
        );
        embedded.insert(uri_mr.clone(), encode_rgb_png(res as u32, res as u32, &mr)?);
        embedded.insert(
            uri_nrm.clone(),
            encode_rgb_png(res as u32, res as u32, &normal_rgb)?,
        );

        let material = Material {
            name: Some(mat_name.to_owned()),
            base_color: [1.0, 1.0, 1.0, 1.0],
            metallic: 1.0,
            roughness: 1.0,
            double_sided: opts.double_sided,
            base_color_texture: Some(TextureReference {
                uri: uri_albedo,
                tex_coord: 0,
            }),
            metallic_roughness_texture: Some(TextureReference {
                uri: uri_mr,
                tex_coord: 0,
            }),
            normal_texture: Some(TextureReference {
                uri: uri_nrm,
                tex_coord: 0,
            }),
            normal_scale: Some(1.0),
            ..Default::default()
        };
        return Ok(CharacterPbrOutput { material, embedded });
    }

    let base = opts.base_color;
    let sec = opts
        .secondary_color
        .unwrap_or([base[0] * 0.45, base[1] * 0.45, base[2] * 0.48]);
    let hi = [
        (base[0] * 1.42 + 0.08).min(1.0),
        (base[1] * 1.40 + 0.08).min(1.0),
        (base[2] * 1.38 + 0.08).min(1.0),
    ];

    for y in 0..res {
        let v = y as f32 / (res - 1).max(1) as f32;
        let top_grad = (1.14 - 0.36 * v).clamp(0.72, 1.15);
        for x in 0..res {
            let u = x as f32 / (res - 1).max(1) as f32;
            let idx = y * res + x;
            let o = idx * 3;
            let n = fbm(u, v, 6.0, 3, opts.seed);
            let brush = brush_fbm(u, v, opts.seed);
            let fine = value_noise(u, v, 24.0, opts.seed.wrapping_add(17));

            let mut col;
            let mut m;
            let mut r;
            let mut hval = 0.5 + 0.14 * brush;
            let mut em = [0.0f32; 3];

            match opts.style {
                CharacterMaterialStyle::HeroPlate => {
                    let streaks = brush_fbm(u * 1.3, v * 0.85, opts.seed + 31);
                    let bd = u.min(1.0 - u).min(v).min(1.0 - v);
                    let bevel_hi = (1.0 - (bd - 0.055).abs() / 0.028).clamp(0.0, 1.0);
                    let seam = (1.0 - bd / 0.020).clamp(0.0, 1.0);
                    // Blizzard painterly metal ramp: warm golden top-key lift, cool violet-slate shadow troughs!
                    let base_mix = (0.30 + 0.70 * brush).clamp(0.0, 1.0);
                    let cool_sec = [
                        sec[0] * 0.90,
                        sec[1] * 0.94,
                        (sec[2] * 1.12 + 0.03).min(1.0),
                    ];
                    let warm_base = [
                        (base[0] * 1.05 + 0.02).min(1.0),
                        (base[1] * 1.02 + 0.01).min(1.0),
                        base[2] * 0.98,
                    ];
                    col = scale3(lerp3(cool_sec, warm_base, base_mix), top_grad * 1.07);
                    col = scale3(col, 0.91 + 0.18 * streaks);
                    col = lerp3(col, hi, 0.58 * bevel_hi);
                    col = scale3(col, 1.0 - 0.50 * seam);
                    hval = 0.5 + 0.12 * brush + 0.10 * streaks + 0.24 * bevel_hi - 0.28 * seam;
                    m = (opts.metallic - 0.10 * seam).clamp(0.0, 1.0);
                    r = (opts.roughness + 0.14 * (1.0 - brush) - 0.12 * bevel_hi + 0.20 * seam)
                        .clamp(0.14, 0.92);
                    // Optional targeted crisp beveled metallic border trim (respects trim_edges!)
                    if let Some(tr) = opts.trim_color {
                        let tw = opts.trim_width.clamp(0.015, 0.16);
                        let in_trim = match opts.trim_edges {
                            TrimEdgeMode::None => false,
                            TrimEdgeMode::BottomOnly => v > 1.0 - tw,
                            TrimEdgeMode::TopOnly => v < tw,
                            TrimEdgeMode::TopBottom => v > 1.0 - tw || v < tw,
                            TrimEdgeMode::OpenCoat => {
                                v > 1.0 - tw || u < tw * 0.72 || u > 1.0 - tw * 0.72
                            }
                            TrimEdgeMode::Border => bd < tw,
                        };
                        let in_groove = !in_trim
                            && match opts.trim_edges {
                                TrimEdgeMode::None => false,
                                TrimEdgeMode::BottomOnly => v > 1.0 - tw - 0.020,
                                TrimEdgeMode::TopOnly => v < tw + 0.020,
                                TrimEdgeMode::TopBottom => v > 1.0 - tw - 0.020 || v < tw + 0.020,
                                TrimEdgeMode::OpenCoat => {
                                    v > 1.0 - tw - 0.020
                                        || u < tw * 0.72 + 0.018
                                        || u > 1.0 - tw * 0.72 - 0.018
                                }
                                TrimEdgeMode::Border => bd < tw + 0.022,
                            };
                        if in_trim {
                            let tr_hi = [
                                (tr[0] * 1.32 + 0.08).min(1.0),
                                (tr[1] * 1.32 + 0.08).min(1.0),
                                (tr[2] * 1.32 + 0.08).min(1.0),
                            ];
                            col = scale3(lerp3(tr, tr_hi, 0.45 * bevel_hi), top_grad);
                            m = (opts.metallic + 0.10).clamp(0.35, 0.95);
                            r = (opts.roughness - 0.08).clamp(0.14, 0.72);
                            hval += 0.20;
                        } else if in_groove {
                            col = scale3(col, 0.50);
                            hval -= 0.22;
                        }
                    }
                    if opts.rust_amount > 0.01 {
                        let rn = fbm(u, v, 10.0, 4, opts.seed + 211);
                        let rm = ((rn - (0.60 - 0.30 * opts.rust_amount)) * 4.2).clamp(0.0, 1.0);
                        col = lerp3(col, [0.46, 0.19, 0.08], rm);
                        m *= 1.0 - 0.78 * rm;
                        r = (r + 0.42 * rm).clamp(0.15, 0.96);
                        hval -= 0.16 * rm;
                    }
                }
                CharacterMaterialStyle::Chainmail => {
                    let gx = (u * 24.0).fract() - 0.5;
                    let gy = (v * 28.0).fract() - 0.5;
                    let gx2 = (u * 24.0 + 0.5).fract() - 0.5;
                    let gy2 = (v * 28.0 + 0.5).fract() - 0.5;
                    let d1 = ((gx * 1.1).powi(2) + (gy * 1.35).powi(2)).sqrt();
                    let d2 = ((gx2 * 1.1).powi(2) + (gy2 * 1.35).powi(2)).sqrt();
                    let ring = (1.0 - (d1 - 0.34).abs() / 0.13)
                        .clamp(0.0, 1.0)
                        .max((1.0 - (d2 - 0.34).abs() / 0.13).clamp(0.0, 1.0));
                    col = scale3(
                        lerp3([0.10, 0.11, 0.13], base, ring),
                        top_grad * (0.9 + 0.2 * n),
                    );
                    m = (0.20 + 0.72 * ring).clamp(0.0, 0.95);
                    r = (0.76 - 0.40 * ring).clamp(0.24, 0.88);
                    hval = 0.2 + 0.75 * ring;
                }
                CharacterMaterialStyle::WovenCloth => {
                    let weave = 0.5
                        + 0.16 * (u * res as f32 * 0.95).sin()
                        + 0.16 * (v * res as f32 * 0.95).sin();
                    let fold = 0.5 + 0.5 * (u * TAU * 5.0 + 0.45 * (brush - 0.5)).cos();
                    let cool_sec = [
                        sec[0] * 0.88,
                        sec[1] * 0.92,
                        (sec[2] * 1.14 + 0.03).min(1.0),
                    ];
                    col = scale3(lerp3(cool_sec, base, 0.38 + 0.62 * fold), top_grad * 1.06);
                    col = scale3(col, 0.92 + 0.12 * brush + 0.03 * weave);
                    m = 0.02;
                    r = (0.82 - 0.10 * fold).clamp(0.64, 0.95);
                    hval = 0.45 + 0.24 * fold + 0.05 * weave;
                    if let Some(tr) = opts.trim_color {
                        let band = opts.trim_width.clamp(0.015, 0.14);
                        let in_trim = match opts.trim_edges {
                            TrimEdgeMode::None => false,
                            TrimEdgeMode::BottomOnly => v > 1.0 - band,
                            TrimEdgeMode::TopOnly => v < band,
                            TrimEdgeMode::TopBottom => v > 1.0 - band || v < band,
                            TrimEdgeMode::OpenCoat => {
                                v > 1.0 - band || u < band * 0.65 || u > 1.0 - band * 0.65
                            }
                            TrimEdgeMode::Border => {
                                v > 1.0 - band
                                    || v < band * 0.50
                                    || u < band * 0.55
                                    || u > 1.0 - band * 0.55
                            }
                        };
                        let in_stitch = !in_trim
                            && match opts.trim_edges {
                                TrimEdgeMode::None => false,
                                TrimEdgeMode::BottomOnly => v > 1.0 - band - 0.018,
                                TrimEdgeMode::TopOnly => v < band + 0.018,
                                TrimEdgeMode::TopBottom => {
                                    v > 1.0 - band - 0.018 || v < band + 0.018
                                }
                                TrimEdgeMode::OpenCoat => {
                                    v > 1.0 - band - 0.018
                                        || u < band * 0.65 + 0.015
                                        || u > 1.0 - band * 0.65 - 0.015
                                }
                                TrimEdgeMode::Border => {
                                    v > 1.0 - band - 0.018
                                        || v < band * 0.50 + 0.015
                                        || u < band * 0.55 + 0.015
                                        || u > 1.0 - band * 0.55 - 0.015
                                }
                            };
                        if in_trim {
                            col = scale3(tr, top_grad * 1.06);
                            r = 0.50;
                            m = 0.16;
                            hval += 0.14;
                        } else if in_stitch {
                            col = scale3(col, 0.56);
                            hval -= 0.12;
                        }
                    }
                }
                CharacterMaterialStyle::SunTabard => {
                    let weave = 0.5
                        + 0.25 * (u * res as f32 * 1.2).sin()
                        + 0.25 * (v * res as f32 * 1.2).sin();
                    let fold = 0.5 + 0.5 * (u * TAU * 3.0).cos();
                    col = scale3(
                        lerp3(sec, base, 0.45 + 0.55 * fold),
                        top_grad * (0.94 + 0.06 * weave),
                    );
                    m = 0.02;
                    r = 0.82;
                    hval = 0.5 + 0.14 * fold + 0.05 * weave;
                    let tr = opts.trim_color.unwrap_or([0.85, 0.66, 0.24]);
                    if v > 0.925 || u < 0.055 || u > 0.945 {
                        col = scale3(tr, top_grad);
                        m = 0.35;
                        r = 0.42;
                        hval += 0.10;
                    }
                    // Aspect-corrected 12-ray Golden Sunburst on upper chest (u=0.5, v=0.30)!
                    let dx = (u - 0.5) / 1.85;
                    let dy = v - 0.30;
                    let dist = (dx * dx + dy * dy).sqrt();
                    let ang = dy.atan2(dx);
                    let ray_phase = ((ang / TAU + 1.0) * 12.0).fract();
                    let ray_tri = 1.0 - (ray_phase - 0.5).abs() * 2.0;
                    let ray_len = 0.095 + 0.105 * ray_tri.powf(1.6);
                    if dist < 0.090 {
                        let inner = if dist < 0.062 { [0.98, 0.82, 0.32] } else { tr };
                        col = inner;
                        m = 0.55;
                        r = 0.32;
                        hval += 0.14;
                    } else if dist < ray_len {
                        col = tr;
                        m = 0.45;
                        r = 0.36;
                        hval += 0.10;
                    }
                }
                CharacterMaterialStyle::LayeredFur => {
                    let strands = value_noise(u, v * 0.22, 36.0, opts.seed + 13) * 0.62
                        + value_noise(u, v, 14.0, opts.seed + 29) * 0.38;
                    // Rich root-to-tip stylized fur ramp (dark roots -> warm mid -> bright frosted tips!)
                    let tip_t = ((v - 0.58) / 0.42).clamp(0.0, 1.0);
                    let root_t = (v / 0.34).clamp(0.0, 1.0);
                    let mid_col =
                        lerp3(sec, base, (0.28 + 0.72 * root_t) * (0.65 + 0.55 * strands));
                    let tip_col = opts.trim_color.unwrap_or(hi);
                    col = lerp3(mid_col, tip_col, tip_t * 0.62);
                    m = 0.0;
                    r = 0.90;
                    hval = strands * (0.5 + 0.5 * root_t);
                }
                CharacterMaterialStyle::StitchedLeather => {
                    col = scale3(base, top_grad * (0.76 + 0.34 * n + 0.08 * fine));
                    let stitch = ((v - 0.12).abs() < 0.018 || (v - 0.88).abs() < 0.018)
                        && ((u * 28.0).fract() < 0.55);
                    if stitch {
                        col = lerp3(col, [0.76, 0.60, 0.40], 0.52);
                        hval += 0.18;
                    }
                    m = 0.04;
                    r = (0.76 - 0.14 * n).clamp(0.50, 0.92);
                }
                CharacterMaterialStyle::AgedBone => {
                    col = scale3(lerp3(sec, base, 0.48 + 0.52 * n), top_grad);
                    m = 0.02;
                    r = (0.76 - 0.14 * n).clamp(0.55, 0.90);
                    hval = 0.45 + 0.18 * n;
                }
                CharacterMaterialStyle::StylizedSkin => {
                    // Phase 31: WoW painterly skin with soft warm nose/cheek/lip blush, cool brow shadow, and smooth shading!
                    let hood_ao = if opts.hood_shadow {
                        (0.64 + 0.36 * ((v - 0.18) / 0.34).clamp(0.0, 1.0)).clamp(0.64, 1.0)
                    } else {
                        1.0
                    };
                    let warm_cheek =
                        (-((u - 0.5) / 0.25).powi(2) - ((v - 0.54) / 0.14).powi(2)).exp();
                    let lip_tint =
                        (-((u - 0.5) / 0.09).powi(2) - ((v - 0.72) / 0.035).powi(2)).exp();
                    let jaw_sh = if opts.stubble && v > 0.66 && (u - 0.5).abs() < 0.28 {
                        0.85
                    } else {
                        1.0
                    };
                    col = scale3(
                        lerp3(sec, base, 0.62 + 0.38 * brush),
                        top_grad * hood_ao * jaw_sh,
                    );
                    col = [
                        (col[0] + 0.08 * warm_cheek + 0.09 * lip_tint).min(1.0),
                        (col[1] + 0.02 * warm_cheek - 0.04 * lip_tint).clamp(0.0, 1.0),
                        (col[2] + 0.01 * warm_cheek - 0.03 * lip_tint).clamp(0.0, 1.0),
                    ];
                    m = 0.0;
                    r = 0.64;
                    hval = 0.50 + 0.03 * brush;
                }
                CharacterMaterialStyle::StylizedEye => {
                    // Phase 31: WoW / Pixar hand-painted iris with dark limbal ring, glowing lower crescent,
                    // radial iris fibers, crisp black pupil, upper-lid shadow, and glossy white catchlights!
                    let dx = (u - 0.5) * 2.0;
                    let dy = (v - 0.5) * 2.0;
                    let dist = (dx * dx + dy * dy).sqrt();
                    let ang = dy.atan2(dx);
                    let fibers =
                        0.5 + 0.5 * (ang * 14.0).sin() * 0.55 + 0.25 * (ang * 29.0 + 1.2).cos();
                    let limbal = ((dist - 0.72) / 0.26).clamp(0.0, 1.0);
                    let upper_lid_shadow =
                        (0.48 + 0.52 * ((v - 0.20) / 0.32).clamp(0.0, 1.0)).clamp(0.45, 1.0);
                    let lower_bounce = (1.0 + 0.42 * ((v - 0.50) / 0.36).clamp(0.0, 1.0)).min(1.42);

                    let iris_hi = [
                        (base[0] * 1.45 + 0.12).min(1.0),
                        (base[1] * 1.45 + 0.12).min(1.0),
                        (base[2] * 1.45 + 0.12).min(1.0),
                    ];
                    let dark_ring = [base[0] * 0.18, base[1] * 0.20, base[2] * 0.26];
                    col = lerp3(base, iris_hi, (0.35 + 0.45 * fibers) * (1.0 - limbal));
                    col = lerp3(col, dark_ring, limbal.powf(1.4));
                    col = scale3(col, upper_lid_shadow * lower_bounce);

                    // Crisp deep black pupil
                    if dist < 0.36 {
                        let p_edge = ((0.36 - dist) / 0.06).clamp(0.0, 1.0);
                        col = lerp3(col, [0.03, 0.03, 0.05], p_edge);
                    }
                    // Primary & secondary studio specular catchlights!
                    let c1 = ((u - 0.36).powi(2) + (v - 0.33).powi(2)).sqrt();
                    let c2 = ((u - 0.64).powi(2) + (v - 0.62).powi(2)).sqrt();
                    if c1 < 0.13 {
                        let cw = (1.0 - c1 / 0.13).powf(0.5);
                        col = lerp3(col, [1.0, 0.99, 0.97], cw);
                    } else if c2 < 0.065 {
                        let cw = (1.0 - c2 / 0.065).powf(0.5);
                        col = lerp3(col, [0.96, 0.98, 1.0], cw * 0.85);
                    }
                    if let Some(ec) = opts.emissive_color {
                        let glow = if dist > 0.34 && dist < 0.82 {
                            0.42 * lower_bounce
                        } else {
                            0.0
                        };
                        em = scale3(ec, glow);
                        has_emissive = true;
                    }
                    m = 0.05;
                    r = 0.08;
                    hval = 0.55;
                }
                CharacterMaterialStyle::StylizedFace => {
                    let cx = (u - 0.5).abs() * 2.0;
                    let side_ao = (1.0 - 0.34 * cx.powf(1.8)).clamp(0.62, 1.0);
                    let hood_ao = if opts.hood_shadow {
                        (0.52 + 0.48 * ((v - 0.10) / 0.36).clamp(0.0, 1.0)).clamp(0.52, 1.0)
                    } else {
                        1.0
                    };
                    col = scale3(base, side_ao * hood_ao * (0.95 + 0.08 * n));
                    // Warm nose/cheek glow
                    let nose_hi = (-((u - 0.5) / 0.06).powi(2) - ((v - 0.54) / 0.14).powi(2)).exp();
                    col = [
                        (col[0] + 0.09 * nose_hi).min(1.0),
                        (col[1] + 0.06 * nose_hi).min(1.0),
                        (col[2] + 0.04 * nose_hi).min(1.0),
                    ];
                    if opts.stubble && v > 0.66 && cx < 0.72 {
                        col = scale3(col, 0.80);
                    }
                    // Eyes & brows (u around 0.37 & 0.63, v around 0.44)
                    for &ex in &[0.37f32, 0.63f32] {
                        let edx = (u - ex) / 0.062;
                        let edy = (v - 0.45) / 0.032;
                        let ed = edx * edx + edy * edy;
                        if ed < 1.35 {
                            col = [0.20, 0.13, 0.11];
                        }
                        if ed < 0.85 {
                            col = [0.90, 0.88, 0.85];
                            let id = ((u - ex) / 0.025).powi(2) + ((v - 0.45) / 0.025).powi(2);
                            if id < 1.0 {
                                col = if opts.hood_shadow {
                                    [0.22, 0.48, 0.66]
                                } else {
                                    [0.32, 0.22, 0.15]
                                };
                            }
                            if id < 0.28 {
                                col = [0.06, 0.06, 0.08];
                            }
                        }
                        // Angled heroic brow
                        let brow_y = 0.39 + (0.5 - (u - 0.5).abs() * 0.4) * 0.02;
                        if (u - ex).abs() < 0.082 && (v - brow_y).abs() < 0.018 {
                            col = [0.22, 0.14, 0.10];
                        }
                    }
                    // Mouth shadow
                    if (u - 0.5).abs() < 0.085 && (v - 0.70).abs() < 0.012 {
                        col = [0.42, 0.22, 0.18];
                    }
                    m = 0.0;
                    r = 0.72;
                }
                CharacterMaterialStyle::SkullFace => {
                    col = scale3(lerp3(sec, base, 0.45 + 0.55 * n), top_grad);
                    for &ex in &[0.35f32, 0.65f32] {
                        let d = ((u - ex) / 0.10).powi(2) + ((v - 0.46) / 0.10).powi(2);
                        if d < 1.0 {
                            col = [0.05, 0.04, 0.04];
                        }
                    }
                    // Nasal cavity
                    if (u - 0.5).abs() < 0.055 && v > 0.54 && v < 0.68 {
                        col = [0.06, 0.05, 0.05];
                    }
                    // Teeth bars
                    if (u - 0.5).abs() < 0.15 && (v - 0.78).abs() < 0.055 {
                        let tooth_line = ((u * 26.0).fract() < 0.18) || (v - 0.78).abs() < 0.008;
                        col = if tooth_line {
                            [0.14, 0.11, 0.09]
                        } else {
                            [0.90, 0.86, 0.74]
                        };
                    }
                    m = 0.02;
                    r = 0.76;
                }
                CharacterMaterialStyle::GnollFace => {
                    let spots = fbm(u, v, 14.0, 2, opts.seed + 88);
                    let sm = ((spots - 0.56) * 5.0).clamp(0.0, 1.0);
                    col = lerp3(scale3(base, 0.85 + 0.25 * n), sec, 0.65 * sm);
                    // Dark wet muzzle & snout
                    if ((u - 0.5) / 0.20).powi(2) + ((v - 0.65) / 0.18).powi(2) < 1.0 {
                        col = [0.14, 0.10, 0.08];
                    }
                    // Glowing amber predator eyes!
                    for &ex in &[0.36f32, 0.64f32] {
                        let d = ((u - ex) / 0.048).powi(2) + ((v - 0.42) / 0.030).powi(2);
                        if d < 1.0 {
                            col = [1.0, 0.72, 0.14];
                            em = [1.0, 0.66, 0.12];
                            has_emissive = true;
                        }
                    }
                    m = 0.0;
                    r = 0.88;
                }
                CharacterMaterialStyle::RunedObsidian => {
                    let bd = u.min(1.0 - u).min(v).min(1.0 - v);
                    let bevel_hi = (1.0 - (bd - 0.055).abs() / 0.028).clamp(0.0, 1.0);
                    col = scale3(lerp3(sec, base, 0.35 + 0.65 * n), top_grad * 1.08);
                    col = lerp3(col, hi, 0.62 * bevel_hi);
                    if let Some(tr) = opts.trim_color
                        && bd < 0.062
                    {
                        col = scale3(tr, top_grad);
                    }
                    m = 0.86;
                    r = (0.30 + 0.16 * (1.0 - n) - 0.10 * bevel_hi).clamp(0.16, 0.68);
                    // Glowing angular molten gothic rune sigil!
                    let ec = opts.emissive_color.unwrap_or([1.0, 0.46, 0.09]);
                    let spine = (u - 0.5).abs() < 0.018 && v > 0.14 && v < 0.86;
                    let diamond = ((u - 0.5).abs() + (v - 0.48).abs() - 0.17).abs() < 0.018;
                    let wings = ((v - 0.28 - (u - 0.5).abs() * 0.92).abs() < 0.016)
                        && (u - 0.5).abs() < 0.26;
                    let lower_bar = ((v - 0.72 + (u - 0.5).abs() * 0.75).abs() < 0.015)
                        && (u - 0.5).abs() < 0.18;
                    if spine || diamond || wings || lower_bar {
                        em = ec;
                        col = lerp3(col, ec, 0.72);
                        has_emissive = true;
                    }
                }
                CharacterMaterialStyle::EmissiveCrystal => {
                    let ec = opts.emissive_color.unwrap_or(base);
                    let glow = (0.45 + 0.55 * (1.0 - v) * (0.75 + 0.25 * n)).clamp(0.35, 1.0);
                    col = lerp3(sec, ec, glow);
                    em = scale3(ec, glow);
                    m = 0.08;
                    r = 0.18;
                    has_emissive = true;
                }
            }

            albedo[o] = (col[0].clamp(0.0, 1.0) * 255.0) as u8;
            albedo[o + 1] = (col[1].clamp(0.0, 1.0) * 255.0) as u8;
            albedo[o + 2] = (col[2].clamp(0.0, 1.0) * 255.0) as u8;
            mr[o] = 255;
            mr[o + 1] = (r.clamp(0.05, 0.99) * 255.0) as u8;
            mr[o + 2] = (m.clamp(0.0, 1.0) * 255.0) as u8;
            emissive[o] = (em[0].clamp(0.0, 1.0) * 255.0) as u8;
            emissive[o + 1] = (em[1].clamp(0.0, 1.0) * 255.0) as u8;
            emissive[o + 2] = (em[2].clamp(0.0, 1.0) * 255.0) as u8;
            height[idx] = hval;
        }
    }

    let normal_rgb = height_to_normal_rgb(res, res, &height, 2.4);
    let mut embedded = EmbeddedTextures::new();
    let uri_albedo = format!("{mat_name}_albedo.png");
    let uri_mr = format!("{mat_name}_mr.png");
    let uri_nrm = format!("{mat_name}_normal.png");
    embedded.insert(
        uri_albedo.clone(),
        encode_rgb_png(res as u32, res as u32, &albedo)?,
    );
    embedded.insert(uri_mr.clone(), encode_rgb_png(res as u32, res as u32, &mr)?);
    embedded.insert(
        uri_nrm.clone(),
        encode_rgb_png(res as u32, res as u32, &normal_rgb)?,
    );

    let (emissive_texture, emissive_factor) = if has_emissive {
        let uri_em = format!("{mat_name}_emissive.png");
        embedded.insert(
            uri_em.clone(),
            encode_rgb_png(res as u32, res as u32, &emissive)?,
        );
        let ef = opts.emissive_color.unwrap_or([1.0, 1.0, 1.0]);
        (
            Some(TextureReference {
                uri: uri_em,
                tex_coord: 0,
            }),
            ef,
        )
    } else {
        (None, [0.0, 0.0, 0.0])
    };

    let material = Material {
        name: Some(mat_name.to_owned()),
        base_color: [1.0, 1.0, 1.0, 1.0],
        metallic: 1.0,
        roughness: 1.0,
        double_sided: opts.double_sided,
        base_color_texture: Some(TextureReference {
            uri: uri_albedo,
            tex_coord: 0,
        }),
        metallic_roughness_texture: Some(TextureReference {
            uri: uri_mr,
            tex_coord: 0,
        }),
        normal_texture: Some(TextureReference {
            uri: uri_nrm,
            tex_coord: 0,
        }),
        normal_scale: Some(1.0),
        emissive_texture,
        emissive_factor,
        ..Default::default()
    };

    Ok(CharacterPbrOutput { material, embedded })
}

// ---------------------------------------------------------------------------
// Cross-Subtool Raytraced Contact AO + Geometric Curvature Baker (`COLOR_0`)
// ---------------------------------------------------------------------------

struct TriChunk {
    bmin: [f32; 3],
    bmax: [f32; 3],
    tris: Vec<[[f32; 3]; 3]>,
}

struct OccluderMesh {
    bmin: [f32; 3],
    bmax: [f32; 3],
    chunks: Vec<TriChunk>,
}

#[inline]
fn sub3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
#[inline]
fn add3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
#[inline]
fn mul3(a: [f32; 3], s: f32) -> [f32; 3] {
    [a[0] * s, a[1] * s, a[2] * s]
}
#[inline]
fn dot3(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
#[inline]
fn cross3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
#[inline]
fn norm3(a: [f32; 3]) -> [f32; 3] {
    let l = dot3(a, a).sqrt();
    if l > 1e-8 {
        [a[0] / l, a[1] / l, a[2] / l]
    } else {
        [0.0, 0.0, 1.0]
    }
}

fn ray_aabb(orig: [f32; 3], inv_dir: [f32; 3], bmin: [f32; 3], bmax: [f32; 3], max_t: f32) -> bool {
    let mut tmin = 0.0f32;
    let mut tmax = max_t;
    for i in 0..3 {
        let t0 = (bmin[i] - orig[i]) * inv_dir[i];
        let t1 = (bmax[i] - orig[i]) * inv_dir[i];
        let (lo, hi) = if t0 < t1 { (t0, t1) } else { (t1, t0) };
        tmin = tmin.max(lo);
        tmax = tmax.min(hi);
        if tmax < tmin {
            return false;
        }
    }
    true
}

fn ray_tri(orig: [f32; 3], dir: [f32; 3], tri: &[[f32; 3]; 3], max_t: f32) -> bool {
    let e1 = sub3(tri[1], tri[0]);
    let e2 = sub3(tri[2], tri[0]);
    let p = cross3(dir, e2);
    let det = dot3(e1, p);
    if det.abs() < 1e-7 {
        return false;
    }
    let inv_det = 1.0 / det;
    let tvec = sub3(orig, tri[0]);
    let u = dot3(tvec, p) * inv_det;
    if !(0.0..=1.0).contains(&u) {
        return false;
    }
    let q = cross3(tvec, e1);
    let v = dot3(dir, q) * inv_det;
    if v < 0.0 || u + v > 1.0 {
        return false;
    }
    let t = dot3(e2, q) * inv_det;
    t > 0.004 && t < max_t
}

/// Normalizes a face's corner UVs cleanly into `[0.0, 1.0]` without tearing across UV seams,
/// so both smart-material baking and per-style UV atlas remapping align bit-for-bit!
pub fn normalize_face_uvs(raw: &[[f32; 2]]) -> Vec<[f32; 2]> {
    if raw.is_empty() {
        return Vec::new();
    }
    let mut u_min = f32::INFINITY;
    let mut v_min = f32::INFINITY;
    for uv in raw {
        u_min = u_min.min(uv[0]);
        v_min = v_min.min(uv[1]);
    }
    let u_off = u_min.floor();
    let v_off = v_min.floor();
    raw.iter()
        .map(|uv| {
            [
                (uv[0] - u_off).clamp(0.0, 1.0),
                (uv[1] - v_off).clamp(0.0, 1.0),
            ]
        })
        .collect()
}

/// Phase 37 Smart-Material Channel Baker:
/// Bakes 4 dedicated Substance-Painter channels per vertex across ALL subtools into `COLOR_0`:
///   - `c[0]`: Cross-subtool raytraced Contact AO `[0..1]` (deep plate-overlap & joint occlusion)
///   - `c[1]`: True 3D dihedral convex Edge-Wear mask `[0..1]` (sharp armor bevel ridges)
///   - `c[2]`: Blizzard top-down hero skylight & warm key factor `[0..1]`
///   - `c[3]`: Concave dihedral seam / fur-root cavity mask `[0..1]`
pub fn bake_cross_subtool_ao_and_curvature(
    meshes: &mut [&mut PolyMesh],
    ao_rays: u32,
    ao_distance: f32,
    curvature_strength: f32,
) {
    let n_rays = ao_rays.clamp(4, 24) as usize;
    let max_t = ao_distance.clamp(0.05, 1.5);

    let mut occluders: Vec<OccluderMesh> = Vec::with_capacity(meshes.len());
    let mut global_min_z = f32::INFINITY;
    let mut global_max_z = f32::NEG_INFINITY;
    for m in meshes.iter() {
        let mut bmin = [f32::INFINITY; 3];
        let mut bmax = [f32::NEG_INFINITY; 3];
        let mut tris = Vec::with_capacity(m.faces.len());
        for p in m.vertices.values() {
            for i in 0..3 {
                bmin[i] = bmin[i].min(p[i]);
                bmax[i] = bmax[i].max(p[i]);
            }
            global_min_z = global_min_z.min(p[2]);
            global_max_z = global_max_z.max(p[2]);
        }
        for f in m.faces.values() {
            if f.vertices.len() >= 3 {
                let p0 = m.vertices[&f.vertices[0]];
                for i in 1..(f.vertices.len() - 1) {
                    tris.push([
                        p0,
                        m.vertices[&f.vertices[i]],
                        m.vertices[&f.vertices[i + 1]],
                    ]);
                }
            }
        }
        let extents = [bmax[0] - bmin[0], bmax[1] - bmin[1], bmax[2] - bmin[2]];
        let axis = if extents[2] >= extents[0] && extents[2] >= extents[1] {
            2
        } else if extents[0] >= extents[1] {
            0
        } else {
            1
        };
        tris.sort_by(|a, b| {
            let ca = a[0][axis] + a[1][axis] + a[2][axis];
            let cb = b[0][axis] + b[1][axis] + b[2][axis];
            ca.total_cmp(&cb)
        });
        let mut chunks = Vec::with_capacity(tris.len().div_ceil(24));
        for slice in tris.chunks(24) {
            let mut cmin = [f32::INFINITY; 3];
            let mut cmax = [f32::NEG_INFINITY; 3];
            for tri in slice {
                for p in tri {
                    for i in 0..3 {
                        cmin[i] = cmin[i].min(p[i]);
                        cmax[i] = cmax[i].max(p[i]);
                    }
                }
            }
            chunks.push(TriChunk {
                bmin: cmin,
                bmax: cmax,
                tris: slice.to_vec(),
            });
        }
        occluders.push(OccluderMesh { bmin, bmax, chunks });
    }
    let z_span = (global_max_z - global_min_z).max(0.1);

    let mut hemi_dirs: Vec<[f32; 3]> = Vec::with_capacity(n_rays);
    let golden = PI * (3.0 - 5.0f32.sqrt());
    for i in 0..n_rays {
        let z = (i as f32 + 0.5) / n_rays as f32;
        let r = (1.0 - z * z).max(0.0).sqrt();
        let theta = golden * i as f32;
        hemi_dirs.push([theta.cos() * r, theta.sin() * r, z.max(0.14)]);
    }

    let key_dir = norm3([-0.26, -0.66, 0.70]);
    let rim_dir = norm3([0.50, 0.62, 0.60]);

    for mesh in meshes.iter_mut() {
        let mut v_nrm: BTreeMap<VertexId, [f32; 3]> = BTreeMap::new();
        let mut v_nbr_sum: BTreeMap<VertexId, ([f32; 3], u32)> = BTreeMap::new();
        type EdgeFaceNormals = BTreeMap<(VertexId, VertexId), Vec<([f32; 3], [f32; 3])>>;
        let mut edge_faces: EdgeFaceNormals = BTreeMap::new();

        for f in mesh.faces.values() {
            if f.vertices.len() < 3 {
                continue;
            }
            let p0 = mesh.vertices[&f.vertices[0]];
            let p1 = mesh.vertices[&f.vertices[1]];
            let p2 = mesh.vertices[&f.vertices[2]];
            let fnrm_raw = cross3(sub3(p1, p0), sub3(p2, p0));
            let fnrm = norm3(fnrm_raw);
            let mut centroid = [0.0f32; 3];
            for &vid in &f.vertices {
                centroid = add3(centroid, mesh.vertices[&vid]);
            }
            centroid = mul3(centroid, 1.0 / f.vertices.len() as f32);

            for (k, &vid) in f.vertices.iter().enumerate() {
                let e = v_nrm.entry(vid).or_insert([0.0; 3]);
                *e = add3(*e, fnrm_raw);
                let next_v = f.vertices[(k + 1) % f.vertices.len()];
                let np = mesh.vertices[&next_v];
                let entry = v_nbr_sum.entry(vid).or_insert(([0.0; 3], 0));
                entry.0 = add3(entry.0, np);
                entry.1 += 1;
                let ek = if vid < next_v {
                    (vid, next_v)
                } else {
                    (next_v, vid)
                };
                edge_faces.entry(ek).or_default().push((fnrm, centroid));
            }
        }

        // Separate true 3D convex bevel edge-wear vs concave crevice depth per vertex!
        let mut v_convex: BTreeMap<VertexId, f32> = BTreeMap::new();
        let mut v_concave: BTreeMap<VertexId, f32> = BTreeMap::new();
        for (&(u, v), adj) in &edge_faces {
            if adj.len() == 2 {
                let (n0, c0) = adj[0];
                let (n1, c1) = adj[1];
                let d = dot3(n0, n1).clamp(-1.0, 1.0);
                if d < 0.90 {
                    let is_convex = dot3(sub3(c1, c0), n0) < 0.0;
                    let sharp = ((1.0 - d) * 0.90 * curvature_strength).clamp(0.0, 1.0);
                    if is_convex {
                        for vid in [u, v] {
                            let cur = v_convex.entry(vid).or_insert(0.0);
                            *cur = cur.max(sharp);
                        }
                    } else {
                        for vid in [u, v] {
                            let cur = v_concave.entry(vid).or_insert(0.0);
                            *cur = cur.max(sharp);
                        }
                    }
                }
            }
        }

        let mut v_channels: BTreeMap<VertexId, [f32; 4]> = BTreeMap::new();
        for (&vid, &pos) in &mesh.vertices {
            let n = norm3(v_nrm.get(&vid).copied().unwrap_or([0.0, 0.0, 1.0]));
            let up = if n[2].abs() < 0.9 {
                [0.0, 0.0, 1.0]
            } else {
                [1.0, 0.0, 0.0]
            };
            let t = norm3(cross3(up, n));
            let b = cross3(n, t);

            let orig = add3(pos, mul3(n, 0.008));
            let mut blocked = 0u32;
            for &hd in &hemi_dirs {
                let dir = norm3(add3(add3(mul3(t, hd[0]), mul3(b, hd[1])), mul3(n, hd[2])));
                let inv_dir = [
                    if dir[0].abs() > 1e-7 {
                        1.0 / dir[0]
                    } else {
                        1e7
                    },
                    if dir[1].abs() > 1e-7 {
                        1.0 / dir[1]
                    } else {
                        1e7
                    },
                    if dir[2].abs() > 1e-7 {
                        1.0 / dir[2]
                    } else {
                        1e7
                    },
                ];
                let mut hit = false;
                'occ_loop: for occ in &occluders {
                    if !ray_aabb(orig, inv_dir, occ.bmin, occ.bmax, max_t) {
                        continue;
                    }
                    for ch in &occ.chunks {
                        if !ray_aabb(orig, inv_dir, ch.bmin, ch.bmax, max_t) {
                            continue;
                        }
                        for tri in &ch.tris {
                            if ray_tri(orig, dir, tri, max_t) {
                                hit = true;
                                break 'occ_loop;
                            }
                        }
                    }
                }
                if hit {
                    blocked += 1;
                }
            }
            let ao = (1.0 - (blocked as f32 / n_rays as f32) * 0.80).clamp(0.08, 1.0);

            let lap_val = if let Some(&(sum, cnt)) = v_nbr_sum.get(&vid) {
                if cnt > 0 {
                    let avg = mul3(sum, 1.0 / cnt as f32);
                    (dot3(sub3(pos, avg), n) * 20.0 * curvature_strength).clamp(-1.0, 1.0)
                } else {
                    0.0
                }
            } else {
                0.0
            };
            let edge_wear = (v_convex.get(&vid).copied().unwrap_or(0.0) * 0.82
                + lap_val.max(0.0) * 0.42)
                .clamp(0.0, 1.0);
            let cavity = (v_concave.get(&vid).copied().unwrap_or(0.0) * 0.85
                + (-lap_val).max(0.0) * 0.50)
                .clamp(0.0, 1.0);

            // Blizzard hero vertical gradient (brighter head/fur/shoulders/chest -> grounded boots)
            // + warm top-front key light & subtle cool rim!
            let h_frac = ((pos[2] - global_min_z) / z_span).clamp(0.0, 1.0);
            let key_w = (dot3(n, key_dir) * 0.5 + 0.5).clamp(0.0, 1.0);
            let up_w = (n[2] * 0.5 + 0.5).clamp(0.0, 1.0);
            let rim_w = dot3(n, rim_dir).max(0.0).powf(2.0);
            let skylight =
                (0.44 * h_frac + 0.34 * key_w + 0.16 * up_w + 0.06 * rim_w).clamp(0.0, 1.0);

            v_channels.insert(vid, [ao, edge_wear, skylight, cavity]);
        }

        mesh.game_attributes.colors.clear();
        for (&fid, f) in &mesh.faces {
            let cols = f
                .vertices
                .iter()
                .map(|vid| v_channels.get(vid).copied().unwrap_or([1.0, 0.0, 0.5, 0.0]))
                .collect();
            mesh.game_attributes.colors.insert(fid, cols);
        }
    }
}

fn decode_png_rgb(bytes: &[u8]) -> Result<(usize, usize, Vec<u8>), ModelError> {
    let decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    let mut reader = decoder
        .read_info()
        .map_err(|e| invalid(format!("decode png: {e}")))?;
    let mut buf = vec![0u8; reader.output_buffer_size().unwrap_or(0)];
    let info = reader
        .next_frame(&mut buf)
        .map_err(|e| invalid(format!("read png frame: {e}")))?;
    let w = info.width as usize;
    let h = info.height as usize;
    let rgb = match info.color_type {
        png::ColorType::Rgb => buf[..w * h * 3].to_vec(),
        png::ColorType::Rgba => {
            let mut out = Vec::with_capacity(w * h * 3);
            for c in buf[..w * h * 4].as_chunks::<4>().0 {
                out.extend_from_slice(&c[0..3]);
            }
            out
        }
        png::ColorType::Grayscale => {
            let mut out = Vec::with_capacity(w * h * 3);
            for &g in &buf[..w * h] {
                out.extend_from_slice(&[g, g, g]);
            }
            out
        }
        png::ColorType::GrayscaleAlpha => {
            let mut out = Vec::with_capacity(w * h * 3);
            for c in buf[..w * h * 2].as_chunks::<2>().0 {
                out.extend_from_slice(&[c[0], c[0], c[0]]);
            }
            out
        }
        _ => return Err(invalid("unsupported png color type")),
    };
    Ok((w, h, rgb))
}

#[inline]
fn hash2d_f32(x: i32, y: i32, seed: u32) -> f32 {
    let mut h = (x as u32)
        .wrapping_mul(374_761_393)
        .wrapping_add((y as u32).wrapping_mul(668_265_263))
        .wrapping_add(seed.wrapping_mul(1_442_695_041));
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    h ^= h >> 16;
    (h & 0xFFFF) as f32 / 65535.0
}

#[inline]
fn value_noise2d(x: f32, y: f32, seed: u32) -> f32 {
    let ix = x.floor() as i32;
    let iy = y.floor() as i32;
    let fx = x - ix as f32;
    let fy = y - iy as f32;
    let ux = fx * fx * (3.0 - 2.0 * fx);
    let uy = fy * fy * (3.0 - 2.0 * fy);
    let a = hash2d_f32(ix, iy, seed);
    let b = hash2d_f32(ix + 1, iy, seed);
    let c = hash2d_f32(ix, iy + 1, seed);
    let d = hash2d_f32(ix + 1, iy + 1, seed);
    let top = a + (b - a) * ux;
    let bot = c + (d - c) * ux;
    top + (bot - top) * uy
}

/// Encoded `(shaded_albedo_png, roughness_breakup_mr_png, ao_png)` output tuple.
pub type SmartMaterialMaps = (Vec<u8>, Vec<u8>, Vec<u8>);

/// Phase 37 Substance-Painter / Blizzard Smart-Material Baker!
/// Produces bespoke per-subtool `(shaded_albedo_png, roughness_breakup_mr_png, ao_png)` with:
///   1. Pixel-sharp barycentric dihedral hard-edge metallic wear highlights (2-4px painterly bevels!)
///   2. Deep dark inked Contact-AO & concave plate-seam cavity darkening
///   3. Blizzard top-down hero value & warm-sun / cool-shadow hue shift baked into albedo
///   4. Material-aware fur-root darkening & frosted spike tips / leather bevel wear / battle micro-scratches
///   5. True per-pixel Roughness Breakup MR map (shiny scratched edges vs matte grimy crevices!)
pub fn bake_smart_material_maps(
    mesh: &PolyMesh,
    albedo_png: &[u8],
    mr_png: Option<&[u8]>,
    opts: &CharacterMaterialOptions,
    resolution: u32,
) -> Result<SmartMaterialMaps, ModelError> {
    type EdgeFaceAdj = BTreeMap<(VertexId, VertexId), Vec<([f32; 3], [f32; 3])>>;
    let res = resolution.clamp(64, 1024) as usize;
    let (sw, sh, src_rgb) = decode_png_rgb(albedo_png)?;
    let mr_decoded = match mr_png {
        Some(bytes) => decode_png_rgb(bytes).ok(),
        None => None,
    };

    // 1. Precompute true 3D dihedral edge classification per undirected mesh edge!
    //    > 0.0 => sharp convex bevel edge (edge wear!); < 0.0 => sharp concave seam (inked crevice!)
    let mut edge_adj: EdgeFaceAdj = BTreeMap::new();
    for f in mesh.faces.values() {
        if f.vertices.len() < 3 {
            continue;
        }
        let p0 = mesh.vertices[&f.vertices[0]];
        let p1 = mesh.vertices[&f.vertices[1]];
        let p2 = mesh.vertices[&f.vertices[2]];
        let fnrm = norm3(cross3(sub3(p1, p0), sub3(p2, p0)));
        let mut ctr = [0.0f32; 3];
        for &vid in &f.vertices {
            ctr = add3(ctr, mesh.vertices[&vid]);
        }
        ctr = mul3(ctr, 1.0 / f.vertices.len() as f32);
        for k in 0..f.vertices.len() {
            let u = f.vertices[k];
            let v = f.vertices[(k + 1) % f.vertices.len()];
            let ek = if u < v { (u, v) } else { (v, u) };
            edge_adj.entry(ek).or_default().push((fnrm, ctr));
        }
    }
    let mut edge_sharp: BTreeMap<(VertexId, VertexId), f32> = BTreeMap::new();
    for (ek, adj) in &edge_adj {
        if adj.len() == 2 {
            let (n0, c0) = adj[0];
            let (n1, c1) = adj[1];
            let d = dot3(n0, n1).clamp(-1.0, 1.0);
            if d < 0.90 {
                let is_convex = dot3(sub3(c1, c0), n0) < 0.0;
                let mag = ((1.0 - d) * 1.15).clamp(0.0, 1.0);
                edge_sharp.insert(*ek, if is_convex { mag } else { -mag });
            }
        } else if adj.len() == 1 {
            // Open rim edge of an armor plate/fur hem gets crisp subtle edge highlight!
            edge_sharp.insert(*ek, 0.55);
        }
    }

    // 2. Rasterize per-pixel Smart-Material buffers in UV0 space!
    let n_pix = res * res;
    let mut acc_ao = vec![0.0f32; n_pix];
    let mut acc_edge = vec![0.0f32; n_pix];
    let mut acc_sky = vec![0.0f32; n_pix];
    let mut acc_cav = vec![0.0f32; n_pix];
    let mut pix_sharp_edge = vec![0.0f32; n_pix];
    let mut pix_sharp_seam = vec![0.0f32; n_pix];
    let mut weight = vec![0.0f32; n_pix];

    // Edge highlight bandwidth scales gracefully with texture resolution (~2.8px at 256, ~4.2px at 512)
    let edge_band = (res as f32 / 110.0).clamp(2.2, 5.2);
    let seam_band = (res as f32 / 95.0).clamp(2.4, 5.6);

    for (fid, f) in &mesh.faces {
        if f.vertices.len() < 3 || f.corner_uvs.len() != f.vertices.len() {
            continue;
        }
        let cols = match mesh.game_attributes.colors.get(fid) {
            Some(c) if c.len() == f.vertices.len() => c,
            _ => continue,
        };
        let norm_uvs = normalize_face_uvs(&f.corner_uvs);
        let n_v = f.vertices.len();

        for i in 1..(n_v - 1) {
            let vi = [f.vertices[0], f.vertices[i], f.vertices[i + 1]];
            let uvs = [norm_uvs[0], norm_uvs[i], norm_uvs[i + 1]];
            let cs = [cols[0], cols[i], cols[i + 1]];
            let x = [
                uvs[0][0] * (res - 1) as f32,
                uvs[1][0] * (res - 1) as f32,
                uvs[2][0] * (res - 1) as f32,
            ];
            let y = [
                uvs[0][1] * (res - 1) as f32,
                uvs[1][1] * (res - 1) as f32,
                uvs[2][1] * (res - 1) as f32,
            ];
            let area = (x[1] - x[0]) * (y[2] - y[0]) - (y[1] - y[0]) * (x[2] - x[0]);
            let abs_area = area.abs();
            if abs_area < 1e-4 {
                continue;
            }
            let minx = x[0].min(x[1]).min(x[2]).floor().max(0.0) as usize;
            let maxx = x[0].max(x[1]).max(x[2]).ceil().min((res - 1) as f32) as usize;
            let miny = y[0].min(y[1]).min(y[2]).floor().max(0.0) as usize;
            let maxy = y[0].max(y[1]).max(y[2]).ceil().min((res - 1) as f32) as usize;
            // Fixed Bug #2: allow large chiseled plates (up to 96% UV span!) while still ignoring degenerate seam wraps
            if (maxx - minx) > (res * 96) / 100 && (maxy - miny) > (res * 96) / 100 {
                continue;
            }

            // Triangle edge 0 = (v1, v2) opp w0; edge 1 = (v2, v0) opp w1; edge 2 = (v0, v1) opp w2
            let e_pairs = [(vi[1], vi[2]), (vi[2], vi[0]), (vi[0], vi[1])];
            let e_lens = [
                ((x[2] - x[1]).hypot(y[2] - y[1])).max(1e-3),
                ((x[0] - x[2]).hypot(y[0] - y[2])).max(1e-3),
                ((x[1] - x[0]).hypot(y[1] - y[0])).max(1e-3),
            ];
            let e_vals = [
                edge_sharp
                    .get(&if e_pairs[0].0 < e_pairs[0].1 {
                        e_pairs[0]
                    } else {
                        (e_pairs[0].1, e_pairs[0].0)
                    })
                    .copied()
                    .unwrap_or(0.0),
                edge_sharp
                    .get(&if e_pairs[1].0 < e_pairs[1].1 {
                        e_pairs[1]
                    } else {
                        (e_pairs[1].1, e_pairs[1].0)
                    })
                    .copied()
                    .unwrap_or(0.0),
                edge_sharp
                    .get(&if e_pairs[2].0 < e_pairs[2].1 {
                        e_pairs[2]
                    } else {
                        (e_pairs[2].1, e_pairs[2].0)
                    })
                    .copied()
                    .unwrap_or(0.0),
            ];

            for py in miny..=maxy {
                let fy = py as f32 + 0.5;
                for px in minx..=maxx {
                    let fx = px as f32 + 0.5;
                    let w0 = ((x[1] - fx) * (y[2] - fy) - (y[1] - fy) * (x[2] - fx)) / area;
                    let w1 = ((x[2] - fx) * (y[0] - fy) - (y[2] - fy) * (x[0] - fx)) / area;
                    let w2 = 1.0 - w0 - w1;
                    if w0 >= -0.04 && w1 >= -0.04 && w2 >= -0.04 {
                        let idx = py * res + px;
                        acc_ao[idx] += w0 * cs[0][0] + w1 * cs[1][0] + w2 * cs[2][0];
                        acc_edge[idx] += w0 * cs[0][1] + w1 * cs[1][1] + w2 * cs[2][1];
                        acc_sky[idx] += w0 * cs[0][2] + w1 * cs[1][2] + w2 * cs[2][2];
                        acc_cav[idx] += w0 * cs[0][3] + w1 * cs[1][3] + w2 * cs[2][3];
                        weight[idx] += 1.0;

                        // Pixel-exact barycentric distance to each true 3D sharp convex/concave edge!
                        let ws = [w0.max(0.0), w1.max(0.0), w2.max(0.0)];
                        for k in 0..3 {
                            let ev = e_vals[k];
                            if ev > 0.15 {
                                let dist_px = ws[k] * abs_area / e_lens[k];
                                if dist_px < edge_band {
                                    let f_e = (1.0 - dist_px / edge_band).powf(1.55) * ev;
                                    if f_e > pix_sharp_edge[idx] {
                                        pix_sharp_edge[idx] = f_e;
                                    }
                                }
                            } else if ev < -0.15 {
                                let dist_px = ws[k] * abs_area / e_lens[k];
                                if dist_px < seam_band {
                                    let f_s = (1.0 - dist_px / seam_band).powf(1.35) * (-ev);
                                    if f_s > pix_sharp_seam[idx] {
                                        pix_sharp_seam[idx] = f_s;
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    // 3. 2-pass seam dilation to eliminate UV island border cracks
    for _ in 0..2 {
        let pw = weight.clone();
        let pao = acc_ao.clone();
        let ped = acc_edge.clone();
        let psk = acc_sky.clone();
        let pcav = acc_cav.clone();
        let pse = pix_sharp_edge.clone();
        let pss = pix_sharp_seam.clone();
        for y in 0..res {
            for x in 0..res {
                let i = y * res + x;
                if pw[i] > 0.0 {
                    continue;
                }
                let mut sum = [0.0f32; 6];
                let mut cnt = 0.0f32;
                for (dx, dy) in [(-1i32, 0), (1, 0), (0, -1), (0, 1)] {
                    let nx = x as i32 + dx;
                    let ny = y as i32 + dy;
                    if nx >= 0 && nx < res as i32 && ny >= 0 && ny < res as i32 {
                        let ni = ny as usize * res + nx as usize;
                        if pw[ni] > 0.0 {
                            let inv = 1.0 / pw[ni];
                            sum[0] += pao[ni] * inv;
                            sum[1] += ped[ni] * inv;
                            sum[2] += psk[ni] * inv;
                            sum[3] += pcav[ni] * inv;
                            sum[4] += pse[ni];
                            sum[5] += pss[ni];
                            cnt += 1.0;
                        }
                    }
                }
                if cnt > 0.0 {
                    let ic = 1.0 / cnt;
                    acc_ao[i] = sum[0] * ic;
                    acc_edge[i] = sum[1] * ic;
                    acc_sky[i] = sum[2] * ic;
                    acc_cav[i] = sum[3] * ic;
                    pix_sharp_edge[i] = sum[4] * ic;
                    pix_sharp_seam[i] = sum[5] * ic;
                    weight[i] = 1.0;
                }
            }
        }
    }

    // 4. Material-Aware Blizzard Painterly Shading + Roughness-Breakup Compositing!
    let is_metal = opts.metallic >= 0.30;
    let is_fur = opts.roughness >= 0.84 && opts.metallic <= 0.06;
    let seed = opts.seed.wrapping_add(7331);
    let base_r_u8 = (opts.roughness.clamp(0.05, 1.0) * 255.0) as u8;
    let base_m_u8 = (opts.metallic.clamp(0.0, 1.0) * 255.0) as u8;

    let mut out_albedo = vec![0u8; n_pix * 3];
    let mut out_mr = vec![0u8; n_pix * 3];
    let mut out_ao = vec![255u8; n_pix * 3];

    for y in 0..res {
        let sy = (y * sh / res).min(sh - 1);
        let fy = y as f32 / res as f32;
        for x in 0..res {
            let sx = (x * sw / res).min(sw - 1);
            let fx = x as f32 / res as f32;
            let i = y * res + x;
            let so = (sy * sw + sx) * 3;
            let base_r = src_rgb[so] as f32 / 255.0;
            let base_g = src_rgb[so + 1] as f32 / 255.0;
            let base_b = src_rgb[so + 2] as f32 / 255.0;

            let (ao, v_edge, sky, cav, p_edge, p_seam) = if weight[i] > 0.0 {
                let inv = 1.0 / weight[i];
                (
                    (acc_ao[i] * inv).clamp(0.08, 1.0),
                    (acc_edge[i] * inv).clamp(0.0, 1.0),
                    (acc_sky[i] * inv).clamp(0.0, 1.0),
                    (acc_cav[i] * inv).clamp(0.0, 1.0),
                    pix_sharp_edge[i].clamp(0.0, 1.0),
                    pix_sharp_seam[i].clamp(0.0, 1.0),
                )
            } else {
                (1.0, 0.0, 0.55, 0.0, 0.0, 0.0)
            };

            // Painterly hand-brushed organic breakup noise (prevents sterile CG lines!)
            let n_brush = value_noise2d(fx * 26.0, fy * 26.0, seed);
            let n_fine = value_noise2d(fx * 64.0, fy * 64.0, seed ^ 0x9E37);
            let brush_mod = 0.68 + 0.52 * n_brush;
            // Subtle directional battle-nick scratch lines on metal plates
            let scratch = if is_metal {
                let s1 = value_noise2d(fx * 42.0 + fy * 10.0, fy * 8.0, seed ^ 0x51F3);
                let s2 = value_noise2d(fx * 11.0, fy * 46.0 - fx * 12.0, seed ^ 0xA319);
                ((s1.max(s2) - 0.84).max(0.0) * 3.8).clamp(0.0, 0.35) * ao
            } else {
                0.0
            };

            // A) Deep Blizzard Inked Contact-AO & Concave Crevice Darkening!
            let ao_curve = 0.24 + 0.76 * ao.powf(1.22);
            let seam_dark = 1.0 - (cav * 0.36 + p_seam * 0.42).clamp(0.0, 0.58);
            let sky_val = 0.78 + 0.36 * sky; // bright sunlit upper hero -> grounded boots!

            // B) Warm-Key / Cool-Shadow Blizzard Color-Temperature Hue Shift!
            let warm = (sky - 0.48).max(0.0) * 0.14;
            let cool =
                ((0.62 - ao).max(0.0) * 0.24 + (0.50 - sky).max(0.0) * 0.12).clamp(0.0, 0.28);
            let shade_r = ao_curve * seam_dark * sky_val * (1.0 + warm * 0.90 - cool * 0.28);
            let shade_g = ao_curve * seam_dark * sky_val * (1.0 + warm * 0.35 - cool * 0.10);
            let shade_b = ao_curve
                * seam_dark
                * sky_val
                * (1.0 - warm * 0.35 + if is_metal { cool * 0.65 } else { cool * 0.22 });

            let mut fr = base_r * shade_r;
            let mut fg = base_g * shade_g;
            let mut fb = base_b * shade_b;

            // C) Material-Aware Edge-Wear Highlights & Fur-Root/Frosted-Tip Shading!
            let combined_edge =
                (p_edge * 0.92 * brush_mod + v_edge.powf(1.8) * 0.32).clamp(0.0, 1.0);
            if is_metal {
                // Crisp champagne-silver hand-painted metallic edge wear + battle nicks!
                let wear =
                    (combined_edge * 0.62 + scratch * 0.45).clamp(0.0, 0.78) * (0.45 + 0.55 * ao);
                // Blend bright warm-silver specular edge highlight directly into the beveled crest!
                let hi_r = (base_r * 1.48 + 0.28).min(1.0);
                let hi_g = (base_g * 1.44 + 0.27).min(1.0);
                let hi_b = (base_b * 1.40 + 0.25).min(1.0);
                fr = fr * (1.0 - wear) + hi_r * wear;
                fg = fg * (1.0 - wear) + hi_g * wear;
                fb = fb * (1.0 - wear) + hi_b * wear;
            } else if is_fur {
                // Deep dark timber-wolf fur roots (low AO) + frosted warm ash-ivory outer spike tips!
                let root_darken = 0.56 + 0.44 * ao.powf(1.1);
                fr *= root_darken;
                fg *= root_darken;
                fb *= root_darken;
                let frost = (combined_edge * 0.42 + (sky - 0.52).max(0.0) * 0.22 * n_brush)
                    .clamp(0.0, 0.45);
                fr = fr * (1.0 - frost) + (base_r * 1.28 + 0.16).min(1.0) * frost;
                fg = fg * (1.0 - frost) + (base_g * 1.26 + 0.15).min(1.0) * frost;
                fb = fb * (1.0 - frost) + (base_b * 1.22 + 0.14).min(1.0) * frost;
            } else {
                // Leather / Wood / Cloth / Horn: subtle warm worn bevel edge buffing!
                let buff = (combined_edge * 0.32).clamp(0.0, 0.35) * (0.4 + 0.6 * ao);
                fr = fr * (1.0 - buff) + (base_r * 1.32 + 0.10).min(1.0) * buff;
                fg = fg * (1.0 - buff) + (base_g * 1.28 + 0.08).min(1.0) * buff;
                fb = fb * (1.0 - buff) + (base_b * 1.22 + 0.06).min(1.0) * buff;
            }

            let o = i * 3;
            out_albedo[o] = (fr.clamp(0.0, 1.0) * 255.0) as u8;
            out_albedo[o + 1] = (fg.clamp(0.0, 1.0) * 255.0) as u8;
            out_albedo[o + 2] = (fb.clamp(0.0, 1.0) * 255.0) as u8;

            // D) True Per-Pixel Roughness-Breakup MetallicRoughness PNG!
            //    Shiny scratched bevel ridges (low roughness!) vs matte dusty crevices (high roughness!)
            let (mut rough_f, mut metal_f) = if let Some((mw, mh, ref mrgb)) = mr_decoded {
                let mx = (x * mw / res).min(mw - 1);
                let my = (y * mh / res).min(mh - 1);
                let mo = (my * mw + mx) * 3;
                (mrgb[mo + 1] as f32 / 255.0, mrgb[mo + 2] as f32 / 255.0)
            } else {
                (base_r_u8 as f32 / 255.0, base_m_u8 as f32 / 255.0)
            };

            let grime = ((1.0 - ao) * 0.72 + cav * 0.35 + p_seam * 0.45).clamp(0.0, 1.0);
            let micro_var = (n_fine - 0.5) * 0.09;
            if is_metal {
                // Scratched sharp bevels gleam (roughness -> ~0.20, metallic +0.14); seams go matte grimy (~0.80)!
                rough_f =
                    (rough_f - combined_edge * 0.24 - scratch * 0.16 + grime * 0.36 + micro_var)
                        .clamp(0.16, 0.88);
                metal_f = (metal_f + combined_edge * 0.14 - grime * 0.22).clamp(0.12, 0.92);
            } else if is_fur {
                rough_f = (rough_f + grime * 0.08 + micro_var * 0.5).clamp(0.78, 0.96);
                metal_f = 0.0;
            } else {
                // Worn leather/wood edges get subtle satin sheen; crevices stay dry matte!
                rough_f =
                    (rough_f - combined_edge * 0.14 + grime * 0.18 + micro_var).clamp(0.42, 0.94);
            }
            out_mr[o] = 255;
            out_mr[o + 1] = (rough_f * 255.0) as u8;
            out_mr[o + 2] = (metal_f * 255.0) as u8;

            let ao_u8 = ((ao_curve * seam_dark).clamp(0.22, 1.0) * 255.0) as u8;
            out_ao[o] = ao_u8;
            out_ao[o + 1] = ao_u8;
            out_ao[o + 2] = ao_u8;
        }
    }

    Ok((
        encode_rgb_png(res as u32, res as u32, &out_albedo)?,
        encode_rgb_png(res as u32, res as u32, &out_mr)?,
        encode_rgb_png(res as u32, res as u32, &out_ao)?,
    ))
}

/// Packs `N` per-subtool RGB PNG tiles into ONE crisp `cols*tile_res × rows*tile_res` atlas PNG
/// (with 1px clamped border gutter) so multi-subtool heroes keep 100% bespoke Smart-Material Albedo,
/// Roughness-Breakup MR, and Normal maps while staying well under Kiln's 64-image GPU budget!
pub fn pack_rgb_atlas(
    tiles: &[&[u8]],
    cols: usize,
    rows: usize,
    tile_res: usize,
) -> Result<Vec<u8>, ModelError> {
    let aw = cols * tile_res;
    let ah = rows * tile_res;
    let mut atlas = vec![128u8; aw * ah * 3];
    for (idx, tile_bytes) in tiles.iter().enumerate() {
        let col = idx % cols;
        let row = idx / cols;
        if row >= rows {
            break;
        }
        let (tw, th, trgb) = decode_png_rgb(tile_bytes)?;
        let ox = col * tile_res;
        let oy = row * tile_res;
        // Inner playable region [1 .. tile_res - 1] with 1px clamped gutter on all 4 edges!
        let inner = tile_res.saturating_sub(2).max(1);
        for ly in 0..tile_res {
            let iy = ly.saturating_sub(1).min(inner - 1);
            let sy = (iy * th / inner).min(th - 1);
            for lx in 0..tile_res {
                let ix = lx.saturating_sub(1).min(inner - 1);
                let sx = (ix * tw / inner).min(tw - 1);
                let src_o = (sy * tw + sx) * 3;
                let dst_o = ((oy + ly) * aw + (ox + lx)) * 3;
                atlas[dst_o] = trgb[src_o];
                atlas[dst_o + 1] = trgb[src_o + 1];
                atlas[dst_o + 2] = trgb[src_o + 2];
            }
        }
    }
    encode_rgb_png(aw as u32, ah as u32, &atlas)
}

/// Legacy wrapper kept for API compatibility.
pub fn rasterize_ao_curvature_into_textures(
    mesh: &PolyMesh,
    albedo_png: &[u8],
    resolution: u32,
) -> Result<(Vec<u8>, Vec<u8>), ModelError> {
    let opts = CharacterMaterialOptions::default();
    let (alb, _mr, ao) = bake_smart_material_maps(mesh, albedo_png, None, &opts, resolution)?;
    Ok((alb, ao))
}

/// Legacy wrapper kept for API compatibility.
pub fn rasterize_ao_curvature_into_textures_blended(
    mesh: &PolyMesh,
    albedo_png: &[u8],
    resolution: u32,
    _ao_blend: f32,
) -> Result<(Vec<u8>, Vec<u8>), ModelError> {
    let opts = CharacterMaterialOptions::default();
    let (alb, _mr, ao) = bake_smart_material_maps(mesh, albedo_png, None, &opts, resolution)?;
    Ok((alb, ao))
}
