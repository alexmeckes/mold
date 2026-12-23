//! Concept-art and reference-image lookdev alignment and style palette extraction.
//!
//! Pure-Rust `#![forbid(unsafe_code)]` deterministic perceptual lookdev utilities:
//! - [`extract_style_palette`]: decodes any PNG, isolates foreground pixels, runs deterministic
//!   farthest-point-seeded k-means in linear RGB (`k` in `2..=12`), and emits sorted dominant
//!   swatches plus ready-to-use `ColorRamp` stops for `MaterialGraph`.
//! - [`score_against_reference`]: compares a candidate render PNG against a 2D concept-art or
//!   turnaround reference PNG using bounding-box-normalized silhouette IoU, aspect-ratio
//!   similarity, foreground luminance histogram Bhattacharyya similarity, and symmetric
//!   perceptual color-palette alignment, returning a `0..=100` score plus actionable
//!   [`LookdevFeedback`] hints.

use mesh_model::game::material_graph::ColorStop;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, VecDeque};
use std::io::Cursor;

const MIN_PALETTE_K: usize = 2;
const MAX_PALETTE_K: usize = 12;
const MAX_DECODE_PIXELS: usize = 4096 * 4096;
const CANONICAL_SILHOUETTE_GRID: usize = 64;
const LUMA_HIST_BINS: usize = 16;

/// Linear RGBA stop directly consumable by `MaterialGraph` `ColorRamp` nodes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ColorRampStop {
    /// Normalized stop position in `[0.0, 1.0]` ordered from darkest shadow to brightest highlight.
    pub position: f32,
    /// Linear RGBA color `[r, g, b, a]` in `[0.0, 1.0]`.
    pub color: [f32; 4],
}

impl ColorRampStop {
    /// Convert to a `mesh_model::game::material_graph::ColorStop` (`[r, g, b]` in linear RGB).
    pub fn to_material_graph_stop(&self) -> ColorStop {
        ColorStop {
            position: self.position,
            color: [self.color[0], self.color[1], self.color[2]],
        }
    }
}

/// One dominant color swatch recovered from a reference or candidate image.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StyleSwatch {
    /// Uppercase sRGB hex string (`#RRGGBB`).
    pub hex: String,
    /// sRGB color channels in `[0.0, 1.0]`.
    pub srgb: [f32; 3],
    /// Linear-light RGB channels in `[0.0, 1.0]`.
    pub linear_rgb: [f32; 3],
    /// Fraction of foreground pixels assigned to this cluster (`0.0..=1.0`).
    pub coverage: f32,
    /// Rec.709 perceptual luminance in `[0.0, 1.0]` (computed from linear RGB).
    pub luminance: f32,
    /// HSV saturation in `[0.0, 1.0]` (computed from sRGB).
    pub saturation: f32,
}

/// Extracted dominant style palette and ready-to-use `ColorRamp` stops.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StylePaletteReport {
    pub width: u32,
    pub height: u32,
    pub requested_k: usize,
    pub foreground_pixels: usize,
    pub foreground_coverage: f32,
    pub mean_luminance: f32,
    pub mean_saturation: f32,
    /// Dominant swatches sorted by descending `coverage` (ties broken by `hex`).
    pub swatches: Vec<StyleSwatch>,
    /// Linear RGBA stops sorted from darkest to brightest luminance for shader/MaterialGraph ramps.
    pub color_ramp_stops: Vec<ColorRampStop>,
    /// Drop-in `MatNode::ColorRamp { stops }` entries (`position` + linear `[r, g, b]`).
    pub material_graph_stops: Vec<ColorStop>,
}

/// Actionable art-direction feedback hint emitted by [`score_against_reference`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LookdevFeedback {
    pub code: String,
    pub severity: String,
    pub message: String,
    pub metric_value: f32,
    pub target_value: f32,
}

/// Perceptual alignment report comparing a candidate render against a 2D reference image.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LookdevAlignmentReport {
    pub candidate_width: u32,
    pub candidate_height: u32,
    pub reference_width: u32,
    pub reference_height: u32,
    /// Aspect-preserving bounding-box-normalized silhouette Intersection-over-Union in `[0.0, 1.0]`.
    pub silhouette_iou: f32,
    /// Candidate foreground bounding-box aspect ratio (`width / height`).
    pub candidate_aspect_ratio: f32,
    /// Reference foreground bounding-box aspect ratio (`width / height`).
    pub reference_aspect_ratio: f32,
    /// Proportion / aspect ratio similarity `min(a/b, b/a)` in `[0.0, 1.0]`.
    pub proportion_similarity: f32,
    /// Bhattacharyya coefficient between foreground luminance histograms in `[0.0, 1.0]`.
    pub value_histogram_similarity: f32,
    pub candidate_mean_luminance: f32,
    pub reference_mean_luminance: f32,
    pub candidate_luminance_std: f32,
    pub reference_luminance_std: f32,
    /// Symmetric coverage-weighted nearest-swatch perceptual color alignment in `[0.0, 1.0]`.
    pub palette_alignment: f32,
    /// Mean symmetric perceptual RGB distance between candidate and reference palettes.
    pub palette_mean_distance: f32,
    /// Weighted composite alignment score in `0.0..=100.0`.
    pub overall_alignment_score: f32,
    pub reference_palette: StylePaletteReport,
    pub candidate_palette: StylePaletteReport,
    pub feedback: Vec<LookdevFeedback>,
}

#[inline]
fn srgb_to_linear(c: f32) -> f32 {
    let c = c.clamp(0.0, 1.0);
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

#[inline]
fn linear_to_srgb(c: f32) -> f32 {
    let c = c.clamp(0.0, 1.0);
    if c <= 0.0031308 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

#[inline]
fn linear_luminance(rgb: [f32; 3]) -> f32 {
    (0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2]).clamp(0.0, 1.0)
}

#[inline]
fn srgb_luminance_u8(r: u8, g: u8, b: u8) -> f32 {
    ((0.2126 * f32::from(r) + 0.7152 * f32::from(g) + 0.0722 * f32::from(b)) / 255.0)
        .clamp(0.0, 1.0)
}

#[inline]
fn srgb_saturation(rgb: [f32; 3]) -> f32 {
    let max_c = rgb[0].max(rgb[1]).max(rgb[2]);
    let min_c = rgb[0].min(rgb[1]).min(rgb[2]);
    if max_c <= 1e-6 {
        0.0
    } else {
        ((max_c - min_c) / max_c).clamp(0.0, 1.0)
    }
}

#[inline]
fn srgb_hex(rgb: [f32; 3]) -> String {
    let r = (rgb[0].clamp(0.0, 1.0) * 255.0).round() as u8;
    let g = (rgb[1].clamp(0.0, 1.0) * 255.0).round() as u8;
    let b = (rgb[2].clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{r:02X}{g:02X}{b:02X}")
}

/// Perceptual sRGB color distance (Redmean weighted Euclidean distance, normalized to `~0..=1`).
#[inline]
fn perceptual_srgb_distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    let r_mean = 0.5 * (a[0] + b[0]);
    let dr = a[0] - b[0];
    let dg = a[1] - b[1];
    let db = a[2] - b[2];
    let weighted = (2.0 + r_mean) * dr * dr + 4.0 * dg * dg + (3.0 - r_mean) * db * db;
    // Max possible value is 9.0 (pure black vs pure white); dividing by 3.0 normalizes to [0, 1].
    (weighted.max(0.0).sqrt() / 3.0).clamp(0.0, 1.0)
}

fn decode_png_rgba(bytes: &[u8]) -> Result<(u32, u32, Vec<u8>), String> {
    let mut decoder = png::Decoder::new(Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder
        .read_info()
        .map_err(|e| format!("failed to decode PNG header: {e}"))?;
    let info = reader.info();
    let width = info.width;
    let height = info.height;
    let pixel_count = (width as usize)
        .checked_mul(height as usize)
        .ok_or_else(|| "PNG dimensions overflow".to_owned())?;
    if pixel_count == 0 {
        return Err("PNG image is empty (0x0)".to_owned());
    }
    if pixel_count > MAX_DECODE_PIXELS {
        return Err(format!(
            "PNG dimensions {width}x{height} exceed maximum supported pixel count ({MAX_DECODE_PIXELS})"
        ));
    }
    let buf_len = reader
        .output_buffer_size()
        .ok_or_else(|| "PNG decoded buffer size unavailable".to_owned())?;
    let mut buf = vec![0u8; buf_len];
    let frame = reader
        .next_frame(&mut buf)
        .map_err(|e| format!("failed to decode PNG frame: {e}"))?;
    let raw = &buf[..frame.buffer_size()];
    let mut rgba = Vec::with_capacity(pixel_count * 4);
    match frame.color_type {
        png::ColorType::Rgba => rgba.extend_from_slice(raw),
        png::ColorType::Rgb => {
            for px in raw.as_chunks::<3>().0 {
                rgba.extend_from_slice(&[px[0], px[1], px[2], 255]);
            }
        }
        png::ColorType::Grayscale => {
            for &g in raw {
                rgba.extend_from_slice(&[g, g, g, 255]);
            }
        }
        png::ColorType::GrayscaleAlpha => {
            for px in raw.as_chunks::<2>().0 {
                rgba.extend_from_slice(&[px[0], px[0], px[0], px[1]]);
            }
        }
        other => {
            return Err(format!("unsupported PNG color type: {other:?}"));
        }
    }
    if rgba.len() != pixel_count * 4 {
        return Err(format!(
            "decoded PNG byte count mismatch ({} != {})",
            rgba.len(),
            pixel_count * 4
        ));
    }
    Ok((width, height, rgba))
}

#[inline]
fn rgb_linf(rgba: &[u8], i: usize, target: [u8; 3]) -> u8 {
    let base = i * 4;
    rgba[base]
        .abs_diff(target[0])
        .max(rgba[base + 1].abs_diff(target[1]))
        .max(rgba[base + 2].abs_diff(target[2]))
}

#[inline]
fn rgb_step_linf(rgba: &[u8], i: usize, j: usize) -> u8 {
    let bi = i * 4;
    let bj = j * 4;
    rgba[bi]
        .abs_diff(rgba[bj])
        .max(rgba[bi + 1].abs_diff(rgba[bj + 1]))
        .max(rgba[bi + 2].abs_diff(rgba[bj + 2]))
}

struct ForegroundMask {
    mask: Vec<bool>,
    fg_count: usize,
    bbox: Option<(usize, usize, usize, usize)>,
}

/// Extract a deterministic foreground occupancy mask from an RGBA8 image.
///
/// - When the image uses transparency (`alpha < 20` on `>= 2%` of pixels), foreground is
///   simply `alpha >= 20`.
/// - Otherwise, uses a border-seeded gradient-aware flood-fill from border pixels matching
///   the dominant border backdrop color (with per-step smoothness tolerance so subtle vertical
///   studio gradients like Mold's `render_preview` are stripped cleanly while preserving
///   interior highlights on the subject).
fn extract_foreground_mask(w: usize, h: usize, rgba: &[u8]) -> ForegroundMask {
    let n = w * h;
    let transparent_count = (0..n).filter(|&i| rgba[i * 4 + 3] < 20).count();
    if transparent_count * 50 >= n {
        let mut mask = vec![false; n];
        for (i, slot) in mask.iter_mut().enumerate() {
            *slot = rgba[i * 4 + 3] >= 20;
        }
        return finalize_mask(w, h, mask);
    }

    // Estimate dominant border background color via 4-bit quantized border histogram.
    let mut border_bins: BTreeMap<[u8; 3], (u64, u64, u64, u64)> = BTreeMap::new();
    let mut push_border = |x: usize, y: usize| {
        let b = (y * w + x) * 4;
        let key = [rgba[b] >> 4, rgba[b + 1] >> 4, rgba[b + 2] >> 4];
        let entry = border_bins.entry(key).or_insert((0, 0, 0, 0));
        entry.0 += 1;
        entry.1 += u64::from(rgba[b]);
        entry.2 += u64::from(rgba[b + 1]);
        entry.3 += u64::from(rgba[b + 2]);
    };
    for x in 0..w {
        push_border(x, 0);
        if h > 1 {
            push_border(x, h - 1);
        }
    }
    for y in 1..h.saturating_sub(1) {
        push_border(0, y);
        if w > 1 {
            push_border(w - 1, y);
        }
    }

    let bg_ref = border_bins
        .into_values()
        .max_by_key(|v| v.0)
        .map(|(cnt, sr, sg, sb)| {
            [
                (sr / cnt.max(1)) as u8,
                (sg / cnt.max(1)) as u8,
                (sb / cnt.max(1)) as u8,
            ]
        })
        .unwrap_or([255, 255, 255]);

    // Flood-fill exterior background starting from border pixels close to bg_ref (or smooth
    // vertical gradient continuation along left/right edges).
    let mut is_bg = vec![false; n];
    let mut queue: VecDeque<usize> = VecDeque::new();
    let seed_tol: u8 = 42;
    let step_tol: u8 = 12;
    let max_drift_from_bg: u8 = 54;

    let mut try_seed = |x: usize, y: usize| {
        let idx = y * w + x;
        if !is_bg[idx] && rgb_linf(rgba, idx, bg_ref) <= seed_tol {
            is_bg[idx] = true;
            queue.push_back(idx);
        }
    };
    for x in 0..w {
        try_seed(x, 0);
        if h > 1 {
            try_seed(x, h - 1);
        }
    }
    for y in 1..h.saturating_sub(1) {
        try_seed(0, y);
        if w > 1 {
            try_seed(w - 1, y);
        }
    }

    while let Some(curr) = queue.pop_front() {
        let cx = curr % w;
        let cy = curr / w;
        let neighbors = [
            (cx > 0).then(|| curr - 1),
            (cx + 1 < w).then(|| curr + 1),
            (cy > 0).then(|| curr - w),
            (cy + 1 < h).then(|| curr + w),
        ];
        for next in neighbors.into_iter().flatten() {
            if is_bg[next] {
                continue;
            }
            if rgb_step_linf(rgba, curr, next) <= step_tol
                && rgb_linf(rgba, next, bg_ref) <= max_drift_from_bg
            {
                is_bg[next] = true;
                queue.push_back(next);
            }
        }
    }

    let mut mask: Vec<bool> = is_bg.into_iter().map(|b| !b).collect();
    let fg_count = mask.iter().filter(|&&m| m).count();
    // If image had no removable background (full-bleed or uniform solid), treat opaque pixels as foreground.
    if fg_count == 0 {
        for (i, slot) in mask.iter_mut().enumerate() {
            *slot = rgba[i * 4 + 3] >= 20;
        }
    }
    finalize_mask(w, h, mask)
}

fn finalize_mask(w: usize, h: usize, mask: Vec<bool>) -> ForegroundMask {
    let mut fg_count = 0usize;
    let mut min_x = w;
    let mut max_x = 0usize;
    let mut min_y = h;
    let mut max_y = 0usize;
    for y in 0..h {
        let row = y * w;
        for x in 0..w {
            if mask[row + x] {
                fg_count += 1;
                min_x = min_x.min(x);
                max_x = max_x.max(x);
                min_y = min_y.min(y);
                max_y = max_y.max(y);
            }
        }
    }
    let bbox = if fg_count > 0 {
        Some((min_x, max_x, min_y, max_y))
    } else {
        None
    };
    ForegroundMask {
        mask,
        fg_count,
        bbox,
    }
}

#[derive(Clone, Copy)]
struct QuantizedBin {
    lin_rgb: [f64; 3],
    weight: f64,
}

#[inline]
fn dist_sq_3(a: [f64; 3], b: [f64; 3]) -> f64 {
    let dr = a[0] - b[0];
    let dg = a[1] - b[1];
    let db = a[2] - b[2];
    dr * dr + dg * dg + db * db
}

fn extract_palette_from_decoded(
    width: u32,
    height: u32,
    rgba: &[u8],
    fg: &ForegroundMask,
    k: usize,
) -> Result<StylePaletteReport, String> {
    if !(MIN_PALETTE_K..=MAX_PALETTE_K).contains(&k) {
        return Err(format!(
            "extract_style_palette k must be in {MIN_PALETTE_K}..={MAX_PALETTE_K} (got {k})"
        ));
    }
    let total_pixels = (width as usize) * (height as usize);
    if fg.fg_count == 0 {
        return Err(
            "image contains no opaque foreground pixels to extract palette from".to_owned(),
        );
    }

    // Aggregate foreground pixels into deterministic 6-bit RGB bins (exact linear RGB sums).
    let mut hist: BTreeMap<[u8; 3], (u64, [f64; 3])> = BTreeMap::new();
    let mut total_luma = 0.0f64;
    let mut total_sat = 0.0f64;
    for (i, &is_fg) in fg.mask.iter().enumerate() {
        if !is_fg {
            continue;
        }
        let b = i * 4;
        let r8 = rgba[b];
        let g8 = rgba[b + 1];
        let b8 = rgba[b + 2];
        let sr = f32::from(r8) / 255.0;
        let sg = f32::from(g8) / 255.0;
        let sb = f32::from(b8) / 255.0;
        let lr = f64::from(srgb_to_linear(sr));
        let lg = f64::from(srgb_to_linear(sg));
        let lb = f64::from(srgb_to_linear(sb));
        total_luma += f64::from(linear_luminance([lr as f32, lg as f32, lb as f32]));
        total_sat += f64::from(srgb_saturation([sr, sg, sb]));

        let key = [r8 >> 2, g8 >> 2, b8 >> 2];
        let entry = hist.entry(key).or_insert((0, [0.0; 3]));
        entry.0 += 1;
        entry.1[0] += lr;
        entry.1[1] += lg;
        entry.1[2] += lb;
    }

    let bins: Vec<QuantizedBin> = hist
        .into_values()
        .map(|(cnt, sum)| {
            let w = cnt as f64;
            QuantizedBin {
                lin_rgb: [sum[0] / w, sum[1] / w, sum[2] / w],
                weight: w,
            }
        })
        .collect();

    let effective_k = k.min(bins.len());
    // Deterministic farthest-point seeding:
    // Seed 0 = highest-weight bin (ties broken by deterministic BTreeMap order).
    let mut centers: Vec<[f64; 3]> = Vec::with_capacity(effective_k);
    let mut first_idx = 0usize;
    for (idx, bin) in bins.iter().enumerate() {
        if bin.weight > bins[first_idx].weight {
            first_idx = idx;
        }
    }
    centers.push(bins[first_idx].lin_rgb);

    // Filter out tiny anti-aliasing fringe bins when seeding if enough substantive bins exist.
    let min_seed_weight = ((fg.fg_count as f64) * 0.001).max(1.0);
    let substantive_count = bins.iter().filter(|b| b.weight >= min_seed_weight).count();
    let use_weight_gate = substantive_count >= effective_k;

    while centers.len() < effective_k {
        let mut best_idx: Option<usize> = None;
        let mut best_dist = -1.0f64;
        for (idx, bin) in bins.iter().enumerate() {
            if use_weight_gate && bin.weight < min_seed_weight {
                continue;
            }
            let min_d = centers
                .iter()
                .map(|c| dist_sq_3(bin.lin_rgb, *c))
                .fold(f64::INFINITY, f64::min);
            if min_d > best_dist + 1e-12 {
                best_dist = min_d;
                best_idx = Some(idx);
            }
        }
        if let Some(idx) = best_idx {
            centers.push(bins[idx].lin_rgb);
        } else {
            break;
        }
    }

    // Weighted deterministic Lloyd k-means iterations in linear RGB.
    let mut assignments = vec![0usize; bins.len()];
    for _ in 0..24 {
        let mut sums = vec![[0.0f64; 3]; centers.len()];
        let mut weights = vec![0.0f64; centers.len()];
        for (bi, bin) in bins.iter().enumerate() {
            let mut best_c = 0usize;
            let mut best_d = f64::INFINITY;
            for (ci, c) in centers.iter().enumerate() {
                let d = dist_sq_3(bin.lin_rgb, *c);
                if d < best_d {
                    best_d = d;
                    best_c = ci;
                }
            }
            assignments[bi] = best_c;
            sums[best_c][0] += bin.lin_rgb[0] * bin.weight;
            sums[best_c][1] += bin.lin_rgb[1] * bin.weight;
            sums[best_c][2] += bin.lin_rgb[2] * bin.weight;
            weights[best_c] += bin.weight;
        }
        let mut max_shift_sq = 0.0f64;
        for ci in 0..centers.len() {
            if weights[ci] > 0.0 {
                let next = [
                    sums[ci][0] / weights[ci],
                    sums[ci][1] / weights[ci],
                    sums[ci][2] / weights[ci],
                ];
                max_shift_sq = max_shift_sq.max(dist_sq_3(centers[ci], next));
                centers[ci] = next;
            }
        }
        if max_shift_sq < 1e-9 {
            break;
        }
    }

    // Accumulate final per-cluster weight and exact linear centroid.
    let mut cluster_sums = vec![[0.0f64; 3]; centers.len()];
    let mut cluster_weights = vec![0.0f64; centers.len()];
    for (bi, bin) in bins.iter().enumerate() {
        let ci = assignments[bi];
        cluster_sums[ci][0] += bin.lin_rgb[0] * bin.weight;
        cluster_sums[ci][1] += bin.lin_rgb[1] * bin.weight;
        cluster_sums[ci][2] += bin.lin_rgb[2] * bin.weight;
        cluster_weights[ci] += bin.weight;
    }

    let fg_f64 = fg.fg_count as f64;
    let mut swatches: Vec<StyleSwatch> = Vec::with_capacity(centers.len());
    for ci in 0..centers.len() {
        if cluster_weights[ci] <= 0.0 {
            continue;
        }
        let lin = [
            (cluster_sums[ci][0] / cluster_weights[ci]).clamp(0.0, 1.0) as f32,
            (cluster_sums[ci][1] / cluster_weights[ci]).clamp(0.0, 1.0) as f32,
            (cluster_sums[ci][2] / cluster_weights[ci]).clamp(0.0, 1.0) as f32,
        ];
        let srgb = [
            linear_to_srgb(lin[0]),
            linear_to_srgb(lin[1]),
            linear_to_srgb(lin[2]),
        ];
        swatches.push(StyleSwatch {
            hex: srgb_hex(srgb),
            srgb,
            linear_rgb: lin,
            coverage: (cluster_weights[ci] / fg_f64) as f32,
            luminance: linear_luminance(lin),
            saturation: srgb_saturation(srgb),
        });
    }

    // Sort swatches by descending coverage (deterministic tie-break by hex).
    swatches.sort_by(|a, b| {
        b.coverage
            .total_cmp(&a.coverage)
            .then_with(|| a.hex.cmp(&b.hex))
    });

    // Build MaterialGraph ColorRamp stops ordered darkest -> brightest luminance.
    let mut by_luma = swatches.clone();
    by_luma.sort_by(|a, b| {
        a.luminance
            .total_cmp(&b.luminance)
            .then_with(|| a.hex.cmp(&b.hex))
    });
    let stop_count = by_luma.len();
    let color_ramp_stops: Vec<ColorRampStop> = by_luma
        .iter()
        .enumerate()
        .map(|(i, sw)| {
            let pos = if stop_count <= 1 {
                0.5
            } else {
                (i as f32) / ((stop_count - 1) as f32)
            };
            ColorRampStop {
                position: pos,
                color: [sw.linear_rgb[0], sw.linear_rgb[1], sw.linear_rgb[2], 1.0],
            }
        })
        .collect();
    let material_graph_stops: Vec<ColorStop> = color_ramp_stops
        .iter()
        .map(ColorRampStop::to_material_graph_stop)
        .collect();

    Ok(StylePaletteReport {
        width,
        height,
        requested_k: k,
        foreground_pixels: fg.fg_count,
        foreground_coverage: (fg.fg_count as f32) / (total_pixels.max(1) as f32),
        mean_luminance: (total_luma / fg_f64) as f32,
        mean_saturation: (total_sat / fg_f64) as f32,
        swatches,
        color_ramp_stops,
        material_graph_stops,
    })
}

/// Extract a deterministic `k`-swatch style palette (`k` in `2..=12`) and ready-to-use
/// `MaterialGraph` `ColorRamp` stops from an arbitrary PNG image.
pub fn extract_style_palette(reference_png: &[u8], k: usize) -> Result<StylePaletteReport, String> {
    if !(MIN_PALETTE_K..=MAX_PALETTE_K).contains(&k) {
        return Err(format!(
            "extract_style_palette k must be in {MIN_PALETTE_K}..={MAX_PALETTE_K} (got {k})"
        ));
    }
    let (w, h, rgba) = decode_png_rgba(reference_png)?;
    let fg = extract_foreground_mask(w as usize, h as usize, &rgba);
    extract_palette_from_decoded(w, h, &rgba, &fg, k)
}

/// Resample a foreground mask into a canonical `CANONICAL_SILHOUETTE_GRID` square occupancy grid
/// preserving the mask's true aspect ratio centered inside the grid (invariant to framing/zoom
/// offsets while remaining sensitive to silhouette shape and proportion differences).
fn normalize_silhouette_grid(w: usize, fg: &ForegroundMask) -> Vec<bool> {
    let g = CANONICAL_SILHOUETTE_GRID;
    let mut grid = vec![false; g * g];
    let Some((min_x, max_x, min_y, max_y)) = fg.bbox else {
        return grid;
    };
    let bw = (max_x - min_x + 1) as f64;
    let bh = (max_y - min_y + 1) as f64;
    let span = bw.max(bh).max(1.0);
    let pad_x = 0.5 * (span - bw);
    let pad_y = 0.5 * (span - bh);

    for gy in 0..g {
        let ny = ((gy as f64 + 0.5) / (g as f64)) * span - pad_y;
        if ny < 0.0 || ny >= bh {
            continue;
        }
        let sy = min_y + (ny.floor() as usize).min(max_y - min_y);
        let src_row = sy * w;
        let dst_row = gy * g;
        for gx in 0..g {
            let nx = ((gx as f64 + 0.5) / (g as f64)) * span - pad_x;
            if nx < 0.0 || nx >= bw {
                continue;
            }
            let sx = min_x + (nx.floor() as usize).min(max_x - min_x);
            grid[dst_row + gx] = fg.mask[src_row + sx];
        }
    }
    grid
}

fn foreground_luma_stats(rgba: &[u8], fg: &ForegroundMask) -> ([f64; LUMA_HIST_BINS], f32, f32) {
    let mut hist = [0.0f64; LUMA_HIST_BINS];
    if fg.fg_count == 0 {
        return (hist, 0.0, 0.0);
    }
    let mut sum = 0.0f64;
    let mut sq_sum = 0.0f64;
    for (i, &is_fg) in fg.mask.iter().enumerate() {
        if !is_fg {
            continue;
        }
        let b = i * 4;
        let y = f64::from(srgb_luminance_u8(rgba[b], rgba[b + 1], rgba[b + 2]));
        sum += y;
        sq_sum += y * y;
        let bin = ((y * (LUMA_HIST_BINS as f64)).floor() as usize).min(LUMA_HIST_BINS - 1);
        hist[bin] += 1.0;
    }
    let n = fg.fg_count as f64;
    for slot in &mut hist {
        *slot /= n;
    }
    let mean = sum / n;
    let var = (sq_sum / n - mean * mean).max(0.0);
    (hist, mean as f32, var.sqrt() as f32)
}

fn symmetric_palette_distance(cand: &[StyleSwatch], refer: &[StyleSwatch]) -> f32 {
    if cand.is_empty() || refer.is_empty() {
        return 1.0;
    }
    let directed = |src: &[StyleSwatch], dst: &[StyleSwatch]| -> f32 {
        let mut total = 0.0f32;
        let mut wsum = 0.0f32;
        for s in src {
            let best = dst
                .iter()
                .map(|d| perceptual_srgb_distance(s.srgb, d.srgb))
                .fold(1.0f32, f32::min);
            total += s.coverage * best;
            wsum += s.coverage;
        }
        if wsum > 1e-6 { total / wsum } else { 1.0 }
    };
    0.5 * (directed(refer, cand) + directed(cand, refer))
}

/// Score a candidate render PNG against a 2D concept-art or turnaround reference PNG.
///
/// Computes bounding-box-normalized silhouette IoU, proportion/aspect-ratio similarity,
/// foreground luminance histogram Bhattacharyya similarity, and symmetric color-palette
/// alignment, combining them into a deterministic `0..=100` score with actionable
/// [`LookdevFeedback`] hints.
pub fn score_against_reference(
    candidate_png: &[u8],
    reference_png: &[u8],
) -> Result<LookdevAlignmentReport, String> {
    score_against_reference_with_k(candidate_png, reference_png, 5)
}

/// Variant of [`score_against_reference`] allowing a custom palette cluster count `palette_k` (`2..=12`).
pub fn score_against_reference_with_k(
    candidate_png: &[u8],
    reference_png: &[u8],
    palette_k: usize,
) -> Result<LookdevAlignmentReport, String> {
    if !(MIN_PALETTE_K..=MAX_PALETTE_K).contains(&palette_k) {
        return Err(format!(
            "score_against_reference palette_k must be in {MIN_PALETTE_K}..={MAX_PALETTE_K} (got {palette_k})"
        ));
    }
    let (cw, ch, c_rgba) = decode_png_rgba(candidate_png)?;
    let (rw, rh, r_rgba) = decode_png_rgba(reference_png)?;

    let c_fg = extract_foreground_mask(cw as usize, ch as usize, &c_rgba);
    let r_fg = extract_foreground_mask(rw as usize, rh as usize, &r_rgba);
    if c_fg.fg_count == 0 {
        return Err("candidate PNG contains no foreground pixels".to_owned());
    }
    if r_fg.fg_count == 0 {
        return Err("reference PNG contains no foreground pixels".to_owned());
    }

    // 1. Aspect-preserving normalized Silhouette IoU.
    let c_grid = normalize_silhouette_grid(cw as usize, &c_fg);
    let r_grid = normalize_silhouette_grid(rw as usize, &r_fg);
    let mut inter = 0usize;
    let mut uni = 0usize;
    for (&ca, &ra) in c_grid.iter().zip(r_grid.iter()) {
        if ca && ra {
            inter += 1;
        }
        if ca || ra {
            uni += 1;
        }
    }
    let silhouette_iou = if uni > 0 {
        (inter as f32) / (uni as f32)
    } else {
        0.0
    };

    // 2. Proportion / Aspect Ratio Similarity.
    let aspect_of = |fg: &ForegroundMask| -> f32 {
        match fg.bbox {
            Some((x0, x1, y0, y1)) => ((x1 - x0 + 1) as f32) / ((y1 - y0 + 1).max(1) as f32),
            None => 1.0,
        }
    };
    let candidate_aspect_ratio = aspect_of(&c_fg);
    let reference_aspect_ratio = aspect_of(&r_fg);
    let proportion_similarity = (candidate_aspect_ratio.min(reference_aspect_ratio)
        / candidate_aspect_ratio.max(reference_aspect_ratio).max(1e-6))
    .clamp(0.0, 1.0);

    // 3. Foreground Luminance Histogram Similarity (Bhattacharyya coefficient).
    let (c_hist, candidate_mean_luminance, candidate_luminance_std) =
        foreground_luma_stats(&c_rgba, &c_fg);
    let (r_hist, reference_mean_luminance, reference_luminance_std) =
        foreground_luma_stats(&r_rgba, &r_fg);
    let value_histogram_similarity = c_hist
        .iter()
        .zip(r_hist.iter())
        .map(|(&p, &q)| (p * q).max(0.0).sqrt())
        .sum::<f64>()
        .clamp(0.0, 1.0) as f32;

    // 4. Symmetric Color Palette Alignment.
    let candidate_palette = extract_palette_from_decoded(cw, ch, &c_rgba, &c_fg, palette_k)?;
    let reference_palette = extract_palette_from_decoded(rw, rh, &r_rgba, &r_fg, palette_k)?;
    let palette_mean_distance =
        symmetric_palette_distance(&candidate_palette.swatches, &reference_palette.swatches);
    let palette_alignment = (1.0 - palette_mean_distance * 1.65).clamp(0.0, 1.0);

    // Composite 0..=100 score.
    let overall_alignment_score = (35.0 * silhouette_iou
        + 20.0 * proportion_similarity
        + 20.0 * value_histogram_similarity
        + 25.0 * palette_alignment)
        .clamp(0.0, 100.0);

    // Actionable art-direction feedback hints.
    let mut feedback = Vec::new();
    if candidate_aspect_ratio < reference_aspect_ratio * 0.85 {
        feedback.push(LookdevFeedback {
            code: "silhouette_too_narrow".into(),
            severity: "warning".into(),
            message: format!(
                "silhouette too narrow vs reference (aspect {candidate_aspect_ratio:.2} vs {reference_aspect_ratio:.2}); widen lateral profile or shoulder/base span"
            ),
            metric_value: candidate_aspect_ratio,
            target_value: reference_aspect_ratio,
        });
    } else if candidate_aspect_ratio > reference_aspect_ratio * 1.15 {
        feedback.push(LookdevFeedback {
            code: "silhouette_too_wide".into(),
            severity: "warning".into(),
            message: format!(
                "silhouette too wide vs reference (aspect {candidate_aspect_ratio:.2} vs {reference_aspect_ratio:.2}); slim horizontal footprint or increase vertical height"
            ),
            metric_value: candidate_aspect_ratio,
            target_value: reference_aspect_ratio,
        });
    }
    if silhouette_iou < 0.72 {
        feedback.push(LookdevFeedback {
            code: "silhouette_mismatch".into(),
            severity: "warning".into(),
            message: format!(
                "silhouette IoU ({silhouette_iou:.2}) below target 0.72; refine primary contour breaks and negative-space pockets to match reference"
            ),
            metric_value: silhouette_iou,
            target_value: 0.72,
        });
    }
    if candidate_mean_luminance > reference_mean_luminance + 0.12 {
        feedback.push(LookdevFeedback {
            code: "value_too_bright".into(),
            severity: "warning".into(),
            message: format!(
                "palette value too bright vs reference (mean luma {candidate_mean_luminance:.2} vs {reference_mean_luminance:.2}); darken base albedo or add crevice AO"
            ),
            metric_value: candidate_mean_luminance,
            target_value: reference_mean_luminance,
        });
    } else if candidate_mean_luminance < reference_mean_luminance - 0.12 {
        feedback.push(LookdevFeedback {
            code: "value_too_dark".into(),
            severity: "warning".into(),
            message: format!(
                "palette value too dark vs reference (mean luma {candidate_mean_luminance:.2} vs {reference_mean_luminance:.2}); lift midtone albedo values"
            ),
            metric_value: candidate_mean_luminance,
            target_value: reference_mean_luminance,
        });
    }
    if candidate_luminance_std + 0.05 < reference_luminance_std {
        feedback.push(LookdevFeedback {
            code: "value_too_flat".into(),
            severity: "info".into(),
            message: format!(
                "palette value too flat vs reference (luma std {candidate_luminance_std:.2} vs {reference_luminance_std:.2}); increase focal-vs-body value contrast"
            ),
            metric_value: candidate_luminance_std,
            target_value: reference_luminance_std,
        });
    }
    if palette_alignment < 0.75 {
        feedback.push(LookdevFeedback {
            code: "palette_hue_drift".into(),
            severity: "warning".into(),
            message: format!(
                "hue/saturation drift from reference palette (alignment {palette_alignment:.2} < 0.75); apply reference_palette.material_graph_stops to MaterialGraph ColorRamp"
            ),
            metric_value: palette_alignment,
            target_value: 0.75,
        });
    }

    Ok(LookdevAlignmentReport {
        candidate_width: cw,
        candidate_height: ch,
        reference_width: rw,
        reference_height: rh,
        silhouette_iou,
        candidate_aspect_ratio,
        reference_aspect_ratio,
        proportion_similarity,
        value_histogram_similarity,
        candidate_mean_luminance,
        reference_mean_luminance,
        candidate_luminance_std,
        reference_luminance_std,
        palette_alignment,
        palette_mean_distance,
        overall_alignment_score,
        reference_palette,
        candidate_palette,
        feedback,
    })
}
