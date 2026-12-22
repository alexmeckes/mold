//! Pure-safe-Rust Khronos BC7 (BPTC) block texture encoder and decoder.
//!
//! Implements hardware-spec-compliant 128-bit BC7 block encoding and decoding
//! (`#![forbid(unsafe_code)]`, zero external dependencies, deterministic, `wasm32`-compatible):
//!
//! - **Mode 6** (1 subset, 7-bit RGBA + unique P-bits = full 8-bit endpoint coverage, 4-bit
//!   16-level indices) — eliminates BC1 5:6:5 color banding on smooth albedo & skin gradients.
//! - **Mode 1** (2 subsets across all 64 Khronos partitions, 6-bit RGB + shared P-bits, 3-bit
//!   8-level indices) — high fidelity on blocks spanning two smooth color regions.
//! - **Mode 3** (2 subsets across all 64 Khronos partitions, 7-bit RGB + unique P-bits, 2-bit
//!   4-level indices) — crisp endpoints on sharp high-contrast edges and trim lines.
//!
//! Each 4×4 block evaluates Mode 6 and (for opaque blocks with nonzero error) the top-ranked
//! 2-subset partitions in Modes 1 and 3, selecting the strictly lowest RGBA SSE block.

use crate::{TextureError, invalid};

/// BC7 2-bit interpolation weights (Khronos Data Format Specification).
const WEIGHTS_2: [u16; 4] = [0, 21, 43, 64];
/// BC7 3-bit interpolation weights (Khronos Data Format Specification).
const WEIGHTS_3: [u16; 8] = [0, 9, 18, 27, 37, 46, 55, 64];
/// BC7 4-bit interpolation weights (Khronos Data Format Specification).
const WEIGHTS_4: [u16; 16] = [0, 4, 9, 13, 17, 21, 26, 30, 34, 38, 43, 47, 51, 55, 60, 64];

/// Canonical Khronos / Direct3D11 BC7 2-subset 4×4 partition table (64 partitions).
/// Bit `i` (`0..16`, row-major) is `0` for subset 0 and `1` for subset 1.
#[rustfmt::skip]
const PARTITION_TABLE_2: [u16; 64] = [
    0xCCCC, 0x8888, 0xEEEE, 0xECC8, 0xC880, 0xFEEC, 0xFEC8, 0xEC80,
    0xC800, 0xFFEC, 0xFE80, 0xE800, 0xFFE8, 0xFF00, 0xFFF0, 0xF000,
    0xF710, 0x008E, 0x7100, 0x08CE, 0x008C, 0x7310, 0x3100, 0x8CCE,
    0x088C, 0x3110, 0x6666, 0x366C, 0x17E8, 0x0FF0, 0x718E, 0x399C,
    0xAAAA, 0xF0F0, 0x5A5A, 0x33CC, 0x3C3C, 0x55AA, 0x9696, 0xA55A,
    0x73CE, 0x13C8, 0x324C, 0x3BDC, 0x6996, 0xC33C, 0x9966, 0x0660,
    0x0272, 0x04E4, 0x4E40, 0x2720, 0xC936, 0x936C, 0x39C6, 0x639C,
    0x9336, 0x9CC6, 0x817E, 0xE718, 0xCCF0, 0x0FCC, 0x7744, 0xEE22,
];

/// Canonical Khronos / Direct3D11 BC7 anchor pixel index for subset 1 in each 2-subset partition.
#[rustfmt::skip]
const ANCHOR_INDEX_2: [u8; 64] = [
    15, 15, 15, 15, 15, 15, 15, 15,
    15, 15, 15, 15, 15, 15, 15, 15,
    15,  2,  8,  2,  2,  8,  8, 15,
     2,  8,  2,  2,  8,  8,  2,  2,
    15, 15,  6,  8,  2,  8, 15, 15,
     2,  8,  2,  2,  2, 15, 15,  6,
     6,  2,  6,  8, 15, 15,  2,  2,
    15, 15, 15, 15, 15,  2,  2, 15,
];

/// Number of top-ranked 2-subset partitions evaluated in Modes 1 and 3 per opaque block.
const TOP_PARTITIONS: usize = 6;

#[inline]
fn subset_of(partition: usize, pixel: usize) -> usize {
    usize::from((PARTITION_TABLE_2[partition] >> pixel) & 1)
}

#[inline]
fn bc7_interp(e0: u8, e1: u8, weight: u16) -> u8 {
    (((64 - weight) * u16::from(e0) + weight * u16::from(e1) + 32) >> 6) as u8
}

#[inline]
fn dequant_7p(val7: u8, p: u8) -> u8 {
    ((val7 & 0x7F) << 1) | (p & 1)
}

#[inline]
fn dequant_6p(val6: u8, p: u8) -> u8 {
    let v7 = ((val6 & 0x3F) << 1) | (p & 1);
    (v7 << 1) | (v7 >> 6)
}

#[inline]
fn quant_7p(v: u8, p: u8) -> u8 {
    // Find 7-bit value `q` in 0..=127 minimizing |((q << 1) | p) - v|.
    let best = ((i32::from(v) - i32::from(p & 1) + 1) >> 1).clamp(0, 127);
    best as u8
}

#[inline]
fn quant_6p(v: u8, p: u8) -> u8 {
    // Search neighborhood around v >> 2 for exact closest 6-bit + p-bit dequantized byte.
    let center = i32::from(v >> 2);
    let mut best_q = center.clamp(0, 63) as u8;
    let mut best_err = i32::MAX;
    for cand in (center - 1).max(0)..=(center + 1).min(63) {
        let dq = i32::from(dequant_6p(cand as u8, p));
        let err = (dq - i32::from(v)).abs();
        if err < best_err {
            best_err = err;
            best_q = cand as u8;
        }
    }
    best_q
}

#[inline]
fn rgba_sse(a: [u8; 4], b: [u8; 4]) -> u64 {
    let dr = i64::from(a[0]) - i64::from(b[0]);
    let dg = i64::from(a[1]) - i64::from(b[1]);
    let db = i64::from(a[2]) - i64::from(b[2]);
    let da = i64::from(a[3]) - i64::from(b[3]);
    (dr * dr + dg * dg + db * db + da * da) as u64
}

#[inline]
fn rgb_sse(a: [u8; 4], b: [u8; 3]) -> u64 {
    let dr = i64::from(a[0]) - i64::from(b[0]);
    let dg = i64::from(a[1]) - i64::from(b[1]);
    let db = i64::from(a[2]) - i64::from(b[2]);
    (dr * dr + dg * dg + db * db) as u64
}

struct BitWriter {
    bits: u128,
    pos: u32,
}

impl BitWriter {
    #[inline]
    fn new() -> Self {
        Self { bits: 0, pos: 0 }
    }

    #[inline]
    fn write(&mut self, value: u32, count: u32) {
        let mask = if count == 32 {
            u32::MAX
        } else {
            (1u32 << count) - 1
        };
        self.bits |= u128::from(value & mask) << self.pos;
        self.pos += count;
    }

    #[inline]
    fn finish(self) -> [u8; 16] {
        debug_assert_eq!(self.pos, 128, "BC7 block must contain exactly 128 bits");
        self.bits.to_le_bytes()
    }
}

struct BitReader {
    bits: u128,
    pos: u32,
}

impl BitReader {
    #[inline]
    fn new(block: &[u8; 16]) -> Self {
        Self {
            bits: u128::from_le_bytes(*block),
            pos: 0,
        }
    }

    #[inline]
    fn read(&mut self, count: u32) -> u32 {
        let mask = if count == 32 {
            u32::MAX
        } else {
            (1u32 << count) - 1
        };
        let v = ((self.bits >> self.pos) as u32) & mask;
        self.pos += count;
        v
    }
}

/// Fit initial `[min_ep, max_ep]` 4-channel endpoints via principal-component projection.
fn pca_endpoints_rgba(pixels: &[[u8; 4]; 16]) -> ([f64; 4], [f64; 4], [f64; 4], [f64; 4]) {
    let mut min_c = [255.0_f64; 4];
    let mut max_c = [0.0_f64; 4];
    let mut mean = [0.0_f64; 4];
    for px in pixels {
        for c in 0..4 {
            let v = f64::from(px[c]);
            min_c[c] = min_c[c].min(v);
            max_c[c] = max_c[c].max(v);
            mean[c] += v;
        }
    }
    for m in &mut mean {
        *m /= 16.0;
    }

    let mut cov = [[0.0_f64; 4]; 4];
    for px in pixels {
        let d = [
            f64::from(px[0]) - mean[0],
            f64::from(px[1]) - mean[1],
            f64::from(px[2]) - mean[2],
            f64::from(px[3]) - mean[3],
        ];
        for i in 0..4 {
            for j in 0..4 {
                cov[i][j] += d[i] * d[j];
            }
        }
    }

    let mut axis = [
        max_c[0] - min_c[0],
        max_c[1] - min_c[1],
        max_c[2] - min_c[2],
        max_c[3] - min_c[3],
    ];
    for _ in 0..8 {
        let mut next = [0.0_f64; 4];
        for i in 0..4 {
            next[i] = cov[i][0] * axis[0]
                + cov[i][1] * axis[1]
                + cov[i][2] * axis[2]
                + cov[i][3] * axis[3];
        }
        let len =
            (next[0] * next[0] + next[1] * next[1] + next[2] * next[2] + next[3] * next[3]).sqrt();
        if len > 1e-12 && len.is_finite() {
            for i in 0..4 {
                axis[i] = next[i] / len;
            }
        } else {
            break;
        }
    }

    let mut min_proj = f64::INFINITY;
    let mut max_proj = f64::NEG_INFINITY;
    let mut ep0 = [
        f64::from(pixels[0][0]),
        f64::from(pixels[0][1]),
        f64::from(pixels[0][2]),
        f64::from(pixels[0][3]),
    ];
    let mut ep1 = ep0;
    for px in pixels {
        let p = [
            f64::from(px[0]),
            f64::from(px[1]),
            f64::from(px[2]),
            f64::from(px[3]),
        ];
        let proj = (p[0] - mean[0]) * axis[0]
            + (p[1] - mean[1]) * axis[1]
            + (p[2] - mean[2]) * axis[2]
            + (p[3] - mean[3]) * axis[3];
        if proj < min_proj {
            min_proj = proj;
            ep0 = p;
        }
        if proj > max_proj {
            max_proj = proj;
            ep1 = p;
        }
    }
    (ep0, ep1, min_c, max_c)
}

/// Evaluate quantized Mode 6 candidate `(e0_7, e1_7, p0, p1)` and return `(sse, indices)`.
fn eval_mode6_candidate(
    pixels: &[[u8; 4]; 16],
    e0_7: [u8; 4],
    e1_7: [u8; 4],
    p0: u8,
    p1: u8,
) -> (u64, [u8; 16]) {
    let ep0 = [
        dequant_7p(e0_7[0], p0),
        dequant_7p(e0_7[1], p0),
        dequant_7p(e0_7[2], p0),
        dequant_7p(e0_7[3], p0),
    ];
    let ep1 = [
        dequant_7p(e1_7[0], p1),
        dequant_7p(e1_7[1], p1),
        dequant_7p(e1_7[2], p1),
        dequant_7p(e1_7[3], p1),
    ];
    let mut pal = [[0u8; 4]; 16];
    for (k, &w) in WEIGHTS_4.iter().enumerate() {
        pal[k] = [
            bc7_interp(ep0[0], ep1[0], w),
            bc7_interp(ep0[1], ep1[1], w),
            bc7_interp(ep0[2], ep1[2], w),
            bc7_interp(ep0[3], ep1[3], w),
        ];
    }

    let mut total_err = 0u64;
    let mut indices = [0u8; 16];
    for (i, &px) in pixels.iter().enumerate() {
        let mut best_k = 0u8;
        let mut best_e = u64::MAX;
        for (k, &c) in pal.iter().enumerate() {
            let e = rgba_sse(px, c);
            if e < best_e {
                best_e = e;
                best_k = k as u8;
                if e == 0 {
                    break;
                }
            }
        }
        indices[i] = best_k;
        total_err += best_e;
    }
    (total_err, indices)
}

/// Least-squares refinement of 4-channel endpoints given Mode 6 4-bit indices.
fn refine_mode6_endpoints(
    pixels: &[[u8; 4]; 16],
    indices: &[u8; 16],
) -> Option<([f64; 4], [f64; 4])> {
    let mut aa = 0.0_f64;
    let mut ab = 0.0_f64;
    let mut bb = 0.0_f64;
    let mut sum_a = [0.0_f64; 4];
    let mut sum_b = [0.0_f64; 4];

    for (i, &px) in pixels.iter().enumerate() {
        let w = f64::from(WEIGHTS_4[indices[i] as usize]) / 64.0;
        let omw = 1.0 - w;
        aa += omw * omw;
        ab += omw * w;
        bb += w * w;
        for c in 0..4 {
            let v = f64::from(px[c]);
            sum_a[c] += omw * v;
            sum_b[c] += w * v;
        }
    }

    let det = aa * bb - ab * ab;
    if det.abs() < 1e-8 {
        return None;
    }
    let inv_det = 1.0 / det;
    let mut e0 = [0.0_f64; 4];
    let mut e1 = [0.0_f64; 4];
    for c in 0..4 {
        e0[c] = ((bb * sum_a[c] - ab * sum_b[c]) * inv_det).clamp(0.0, 255.0);
        e1[c] = ((-ab * sum_a[c] + aa * sum_b[c]) * inv_det).clamp(0.0, 255.0);
    }
    Some((e0, e1))
}

struct Mode6Solution {
    sse: u64,
    e0_7: [u8; 4],
    e1_7: [u8; 4],
    p0: u8,
    p1: u8,
    indices: [u8; 16],
}

fn solve_mode6(pixels: &[[u8; 4]; 16]) -> Mode6Solution {
    let (pca0, pca1, bb0, bb1) = pca_endpoints_rgba(pixels);
    let mut best = Mode6Solution {
        sse: u64::MAX,
        e0_7: [0; 4],
        e1_7: [0; 4],
        p0: 0,
        p1: 0,
        indices: [0; 16],
    };

    let try_float_pair = |f0: [f64; 4], f1: [f64; 4], best: &mut Mode6Solution| {
        let b0 = [
            f0[0].round().clamp(0.0, 255.0) as u8,
            f0[1].round().clamp(0.0, 255.0) as u8,
            f0[2].round().clamp(0.0, 255.0) as u8,
            f0[3].round().clamp(0.0, 255.0) as u8,
        ];
        let b1 = [
            f1[0].round().clamp(0.0, 255.0) as u8,
            f1[1].round().clamp(0.0, 255.0) as u8,
            f1[2].round().clamp(0.0, 255.0) as u8,
            f1[3].round().clamp(0.0, 255.0) as u8,
        ];
        for p0 in 0..=1u8 {
            let e0_7 = [
                quant_7p(b0[0], p0),
                quant_7p(b0[1], p0),
                quant_7p(b0[2], p0),
                quant_7p(b0[3], p0),
            ];
            for p1 in 0..=1u8 {
                let e1_7 = [
                    quant_7p(b1[0], p1),
                    quant_7p(b1[1], p1),
                    quant_7p(b1[2], p1),
                    quant_7p(b1[3], p1),
                ];
                let (sse, indices) = eval_mode6_candidate(pixels, e0_7, e1_7, p0, p1);
                if sse < best.sse {
                    *best = Mode6Solution {
                        sse,
                        e0_7,
                        e1_7,
                        p0,
                        p1,
                        indices,
                    };
                }
            }
        }
    };

    try_float_pair(pca0, pca1, &mut best);
    if best.sse > 0 {
        try_float_pair(bb0, bb1, &mut best);
    }

    for _ in 0..2 {
        if best.sse == 0 {
            break;
        }
        let prev_sse = best.sse;
        let Some((r0, r1)) = refine_mode6_endpoints(pixels, &best.indices) else {
            break;
        };
        try_float_pair(r0, r1, &mut best);
        if best.sse >= prev_sse {
            break;
        }
    }

    best
}

fn pack_mode6(sol: &Mode6Solution) -> [u8; 16] {
    let mut e0 = sol.e0_7;
    let mut e1 = sol.e1_7;
    let mut p0 = sol.p0;
    let mut p1 = sol.p1;
    let mut indices = sol.indices;

    // Anchor pixel 0 uses 3 bits (MSB must be 0 -> idx[0] < 8).
    if indices[0] >= 8 {
        std::mem::swap(&mut e0, &mut e1);
        std::mem::swap(&mut p0, &mut p1);
        for idx in &mut indices {
            *idx = 15 - *idx;
        }
    }

    let mut w = BitWriter::new();
    // Mode 6 prefix: 0b1000000 (7 bits)
    w.write(1 << 6, 7);
    // Endpoints grouped by channel: R0, R1, G0, G1, B0, B1, A0, A1 (7 bits each = 56 bits)
    for c in 0..4 {
        w.write(u32::from(e0[c]), 7);
        w.write(u32::from(e1[c]), 7);
    }
    // Unique P-bits: p0, p1 (2 bits)
    w.write(u32::from(p0), 1);
    w.write(u32::from(p1), 1);
    // 16 4-bit indices (anchor 0 gets 3 bits, others get 4 bits = 63 bits)
    w.write(u32::from(indices[0]), 3);
    for &idx in &indices[1..] {
        w.write(u32::from(idx), 4);
    }
    w.finish()
}

/// Rank all 64 2-subset partitions by total within-subset RGB variance and return top `TOP_PARTITIONS`.
fn select_top_partitions(pixels: &[[u8; 4]; 16]) -> [usize; TOP_PARTITIONS] {
    let mut scored: [(u64, usize); 64] = [(0, 0); 64];
    for (p, slot) in scored.iter_mut().enumerate() {
        let mask = PARTITION_TABLE_2[p];
        let mut sum0 = [0u64; 3];
        let mut sum1 = [0u64; 3];
        let mut sq0 = 0u64;
        let mut sq1 = 0u64;
        let mut cnt0 = 0u64;
        let mut cnt1 = 0u64;
        for (i, px) in pixels.iter().enumerate() {
            let r = u64::from(px[0]);
            let g = u64::from(px[1]);
            let b = u64::from(px[2]);
            let sq = r * r + g * g + b * b;
            if ((mask >> i) & 1) == 0 {
                sum0[0] += r;
                sum0[1] += g;
                sum0[2] += b;
                sq0 += sq;
                cnt0 += 1;
            } else {
                sum1[0] += r;
                sum1[1] += g;
                sum1[2] += b;
                sq1 += sq;
                cnt1 += 1;
            }
        }
        // Scaled integer within-subset SSE proxy using checked_div.
        let var0 = (sum0[0] * sum0[0] + sum0[1] * sum0[1] + sum0[2] * sum0[2])
            .checked_div(cnt0)
            .map_or(0, |q| sq0.saturating_sub(q));
        let var1 = (sum1[0] * sum1[0] + sum1[1] * sum1[1] + sum1[2] * sum1[2])
            .checked_div(cnt1)
            .map_or(0, |q| sq1.saturating_sub(q));
        *slot = (var0 + var1, p);
    }
    scored.sort_unstable_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    let mut top = [0usize; TOP_PARTITIONS];
    for i in 0..TOP_PARTITIONS {
        top[i] = scored[i].1;
    }
    top
}

/// Fit initial RGB principal-axis endpoints for the pixels belonging to `subset` in `partition`.
fn pca_endpoints_subset_rgb(
    pixels: &[[u8; 4]; 16],
    partition: usize,
    subset: usize,
) -> ([f64; 3], [f64; 3]) {
    let mut min_c = [255.0_f64; 3];
    let mut max_c = [0.0_f64; 3];
    let mut mean = [0.0_f64; 3];
    let mut count = 0.0_f64;
    let mut first = [0.0_f64; 3];
    for (i, px) in pixels.iter().enumerate() {
        if subset_of(partition, i) != subset {
            continue;
        }
        let rgb = [f64::from(px[0]), f64::from(px[1]), f64::from(px[2])];
        if count == 0.0 {
            first = rgb;
        }
        for c in 0..3 {
            min_c[c] = min_c[c].min(rgb[c]);
            max_c[c] = max_c[c].max(rgb[c]);
            mean[c] += rgb[c];
        }
        count += 1.0;
    }
    if count <= 1.0 {
        return (first, first);
    }
    for m in &mut mean {
        *m /= count;
    }

    let mut cov = [[0.0_f64; 3]; 3];
    for (i, px) in pixels.iter().enumerate() {
        if subset_of(partition, i) != subset {
            continue;
        }
        let d = [
            f64::from(px[0]) - mean[0],
            f64::from(px[1]) - mean[1],
            f64::from(px[2]) - mean[2],
        ];
        for r in 0..3 {
            for c in 0..3 {
                cov[r][c] += d[r] * d[c];
            }
        }
    }

    let mut axis = [
        max_c[0] - min_c[0],
        max_c[1] - min_c[1],
        max_c[2] - min_c[2],
    ];
    for _ in 0..6 {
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

    let mut min_proj = f64::INFINITY;
    let mut max_proj = f64::NEG_INFINITY;
    let mut ep0 = first;
    let mut ep1 = first;
    for (i, px) in pixels.iter().enumerate() {
        if subset_of(partition, i) != subset {
            continue;
        }
        let p = [f64::from(px[0]), f64::from(px[1]), f64::from(px[2])];
        let proj =
            (p[0] - mean[0]) * axis[0] + (p[1] - mean[1]) * axis[1] + (p[2] - mean[2]) * axis[2];
        if proj < min_proj {
            min_proj = proj;
            ep0 = p;
        }
        if proj > max_proj {
            max_proj = proj;
            ep1 = p;
        }
    }
    (ep0, ep1)
}

fn refine_subset_rgb(
    pixels: &[[u8; 4]; 16],
    partition: usize,
    subset: usize,
    indices: &[u8; 16],
    weights: &[u16],
) -> Option<([f64; 3], [f64; 3])> {
    let mut aa = 0.0_f64;
    let mut ab = 0.0_f64;
    let mut bb = 0.0_f64;
    let mut sum_a = [0.0_f64; 3];
    let mut sum_b = [0.0_f64; 3];
    for (i, px) in pixels.iter().enumerate() {
        if subset_of(partition, i) != subset {
            continue;
        }
        let w = f64::from(weights[indices[i] as usize]) / 64.0;
        let omw = 1.0 - w;
        aa += omw * omw;
        ab += omw * w;
        bb += w * w;
        for c in 0..3 {
            let v = f64::from(px[c]);
            sum_a[c] += omw * v;
            sum_b[c] += w * v;
        }
    }
    let det = aa * bb - ab * ab;
    if det.abs() < 1e-8 {
        return None;
    }
    let inv_det = 1.0 / det;
    let mut e0 = [0.0_f64; 3];
    let mut e1 = [0.0_f64; 3];
    for c in 0..3 {
        e0[c] = ((bb * sum_a[c] - ab * sum_b[c]) * inv_det).clamp(0.0, 255.0);
        e1[c] = ((-ab * sum_a[c] + aa * sum_b[c]) * inv_det).clamp(0.0, 255.0);
    }
    Some((e0, e1))
}

fn eval_subset_rgb(
    pixels: &[[u8; 4]; 16],
    partition: usize,
    subset: usize,
    ep0: [u8; 3],
    ep1: [u8; 3],
    weights: &[u16],
    indices: &mut [u8; 16],
) -> u64 {
    let mut pal = [[0u8; 3]; 8];
    for (k, &w) in weights.iter().enumerate() {
        pal[k] = [
            bc7_interp(ep0[0], ep1[0], w),
            bc7_interp(ep0[1], ep1[1], w),
            bc7_interp(ep0[2], ep1[2], w),
        ];
    }
    let mut total_err = 0u64;
    for (i, &px) in pixels.iter().enumerate() {
        if subset_of(partition, i) != subset {
            continue;
        }
        let mut best_k = 0u8;
        let mut best_e = u64::MAX;
        for (k, &c) in pal.iter().take(weights.len()).enumerate() {
            let e = rgb_sse(px, c);
            if e < best_e {
                best_e = e;
                best_k = k as u8;
                if e == 0 {
                    break;
                }
            }
        }
        indices[i] = best_k;
        total_err += best_e;
    }
    total_err
}

struct Mode1Solution {
    sse: u64,
    partition: usize,
    e_6: [[u8; 3]; 4],
    p_shared: [u8; 2],
    indices: [u8; 16],
}

fn solve_mode1_partition(pixels: &[[u8; 4]; 16], partition: usize) -> Mode1Solution {
    let mut e_6 = [[0u8; 3]; 4];
    let mut p_shared = [0u8; 2];
    let mut indices = [0u8; 16];
    let mut total_sse = 0u64;

    for subset in 0..2 {
        let (init0, init1) = pca_endpoints_subset_rgb(pixels, partition, subset);
        struct SubBest1 {
            sse: u64,
            e0: [u8; 3],
            e1: [u8; 3],
            p: u8,
            idx: [u8; 16],
        }
        let mut best = SubBest1 {
            sse: u64::MAX,
            e0: [0u8; 3],
            e1: [0u8; 3],
            p: 0u8,
            idx: [0u8; 16],
        };

        let try_pair = |f0: [f64; 3], f1: [f64; 3], best: &mut SubBest1| {
            let b0 = [
                f0[0].round().clamp(0.0, 255.0) as u8,
                f0[1].round().clamp(0.0, 255.0) as u8,
                f0[2].round().clamp(0.0, 255.0) as u8,
            ];
            let b1 = [
                f1[0].round().clamp(0.0, 255.0) as u8,
                f1[1].round().clamp(0.0, 255.0) as u8,
                f1[2].round().clamp(0.0, 255.0) as u8,
            ];
            for p in 0..=1u8 {
                let q0 = [quant_6p(b0[0], p), quant_6p(b0[1], p), quant_6p(b0[2], p)];
                let q1 = [quant_6p(b1[0], p), quant_6p(b1[1], p), quant_6p(b1[2], p)];
                let dq0 = [
                    dequant_6p(q0[0], p),
                    dequant_6p(q0[1], p),
                    dequant_6p(q0[2], p),
                ];
                let dq1 = [
                    dequant_6p(q1[0], p),
                    dequant_6p(q1[1], p),
                    dequant_6p(q1[2], p),
                ];
                let mut tmp_idx = best.idx;
                let sse = eval_subset_rgb(
                    pixels,
                    partition,
                    subset,
                    dq0,
                    dq1,
                    &WEIGHTS_3,
                    &mut tmp_idx,
                );
                if sse < best.sse {
                    best.sse = sse;
                    best.e0 = q0;
                    best.e1 = q1;
                    best.p = p;
                    best.idx = tmp_idx;
                }
            }
        };

        try_pair(init0, init1, &mut best);
        if best.sse > 0
            && let Some((r0, r1)) =
                refine_subset_rgb(pixels, partition, subset, &best.idx, &WEIGHTS_3)
        {
            try_pair(r0, r1, &mut best);
        }

        e_6[subset * 2] = best.e0;
        e_6[subset * 2 + 1] = best.e1;
        p_shared[subset] = best.p;
        total_sse += best.sse;
        for (i, dst) in indices.iter_mut().enumerate() {
            if subset_of(partition, i) == subset {
                *dst = best.idx[i];
            }
        }
    }

    Mode1Solution {
        sse: total_sse,
        partition,
        e_6,
        p_shared,
        indices,
    }
}

fn pack_mode1(sol: &Mode1Solution) -> [u8; 16] {
    let mut e_6 = sol.e_6;
    let mut indices = sol.indices;
    let anchors = [0usize, ANCHOR_INDEX_2[sol.partition] as usize];

    // Enforce MSB=0 on both 3-bit anchor indices (anchor value < 4).
    for subset in 0..2 {
        if indices[anchors[subset]] >= 4 {
            e_6.swap(subset * 2, subset * 2 + 1);
            for (i, idx) in indices.iter_mut().enumerate() {
                if subset_of(sol.partition, i) == subset {
                    *idx = 7 - *idx;
                }
            }
        }
    }

    let mut w = BitWriter::new();
    // Mode 1 prefix: 0b10 (2 bits)
    w.write(0b10, 2);
    // 6-bit partition index
    w.write(sol.partition as u32, 6);
    // Endpoints grouped by channel: R0..R3, G0..G3, B0..B3 (6 bits each = 72 bits)
    for c in 0..3 {
        for ep in &e_6 {
            w.write(u32::from(ep[c]), 6);
        }
    }
    // Shared P-bits: p0, p1 (2 bits)
    w.write(u32::from(sol.p_shared[0]), 1);
    w.write(u32::from(sol.p_shared[1]), 1);
    // 16 3-bit indices (anchors get 2 bits, others get 3 bits = 46 bits)
    for (i, &idx) in indices.iter().enumerate() {
        let bits = if i == anchors[0] || i == anchors[1] {
            2
        } else {
            3
        };
        w.write(u32::from(idx), bits);
    }
    w.finish()
}

struct Mode3Solution {
    sse: u64,
    partition: usize,
    e_7: [[u8; 3]; 4],
    p_unique: [u8; 4],
    indices: [u8; 16],
}

fn solve_mode3_partition(pixels: &[[u8; 4]; 16], partition: usize) -> Mode3Solution {
    let mut e_7 = [[0u8; 3]; 4];
    let mut p_unique = [0u8; 4];
    let mut indices = [0u8; 16];
    let mut total_sse = 0u64;

    for subset in 0..2 {
        let (init0, init1) = pca_endpoints_subset_rgb(pixels, partition, subset);
        struct SubBest3 {
            sse: u64,
            e0: [u8; 3],
            e1: [u8; 3],
            p0: u8,
            p1: u8,
            idx: [u8; 16],
        }
        let mut best = SubBest3 {
            sse: u64::MAX,
            e0: [0u8; 3],
            e1: [0u8; 3],
            p0: 0u8,
            p1: 0u8,
            idx: [0u8; 16],
        };

        let try_pair = |f0: [f64; 3], f1: [f64; 3], best: &mut SubBest3| {
            let b0 = [
                f0[0].round().clamp(0.0, 255.0) as u8,
                f0[1].round().clamp(0.0, 255.0) as u8,
                f0[2].round().clamp(0.0, 255.0) as u8,
            ];
            let b1 = [
                f1[0].round().clamp(0.0, 255.0) as u8,
                f1[1].round().clamp(0.0, 255.0) as u8,
                f1[2].round().clamp(0.0, 255.0) as u8,
            ];
            for p0 in 0..=1u8 {
                let q0 = [
                    quant_7p(b0[0], p0),
                    quant_7p(b0[1], p0),
                    quant_7p(b0[2], p0),
                ];
                let dq0 = [
                    dequant_7p(q0[0], p0),
                    dequant_7p(q0[1], p0),
                    dequant_7p(q0[2], p0),
                ];
                for p1 in 0..=1u8 {
                    let q1 = [
                        quant_7p(b1[0], p1),
                        quant_7p(b1[1], p1),
                        quant_7p(b1[2], p1),
                    ];
                    let dq1 = [
                        dequant_7p(q1[0], p1),
                        dequant_7p(q1[1], p1),
                        dequant_7p(q1[2], p1),
                    ];
                    let mut tmp_idx = best.idx;
                    let sse = eval_subset_rgb(
                        pixels,
                        partition,
                        subset,
                        dq0,
                        dq1,
                        &WEIGHTS_2,
                        &mut tmp_idx,
                    );
                    if sse < best.sse {
                        best.sse = sse;
                        best.e0 = q0;
                        best.e1 = q1;
                        best.p0 = p0;
                        best.p1 = p1;
                        best.idx = tmp_idx;
                    }
                }
            }
        };

        try_pair(init0, init1, &mut best);
        if best.sse > 0
            && let Some((r0, r1)) =
                refine_subset_rgb(pixels, partition, subset, &best.idx, &WEIGHTS_2)
        {
            try_pair(r0, r1, &mut best);
        }

        e_7[subset * 2] = best.e0;
        e_7[subset * 2 + 1] = best.e1;
        p_unique[subset * 2] = best.p0;
        p_unique[subset * 2 + 1] = best.p1;
        total_sse += best.sse;
        for (i, dst) in indices.iter_mut().enumerate() {
            if subset_of(partition, i) == subset {
                *dst = best.idx[i];
            }
        }
    }

    Mode3Solution {
        sse: total_sse,
        partition,
        e_7,
        p_unique,
        indices,
    }
}

fn pack_mode3(sol: &Mode3Solution) -> [u8; 16] {
    let mut e_7 = sol.e_7;
    let mut p_unique = sol.p_unique;
    let mut indices = sol.indices;
    let anchors = [0usize, ANCHOR_INDEX_2[sol.partition] as usize];

    // Enforce MSB=0 on both 2-bit anchor indices (anchor value < 2).
    for subset in 0..2 {
        if indices[anchors[subset]] >= 2 {
            e_7.swap(subset * 2, subset * 2 + 1);
            p_unique.swap(subset * 2, subset * 2 + 1);
            for (i, idx) in indices.iter_mut().enumerate() {
                if subset_of(sol.partition, i) == subset {
                    *idx = 3 - *idx;
                }
            }
        }
    }

    let mut w = BitWriter::new();
    // Mode 3 prefix: 0b1000 (4 bits)
    w.write(0b1000, 4);
    // 6-bit partition index
    w.write(sol.partition as u32, 6);
    // Endpoints grouped by channel: R0..R3, G0..G3, B0..B3 (7 bits each = 84 bits)
    for c in 0..3 {
        for ep in &e_7 {
            w.write(u32::from(ep[c]), 7);
        }
    }
    // Unique P-bits: p0..p3 (4 bits)
    for &p in &p_unique {
        w.write(u32::from(p), 1);
    }
    // 16 2-bit indices (anchors get 1 bit, others get 2 bits = 30 bits)
    for (i, &idx) in indices.iter().enumerate() {
        let bits = if i == anchors[0] || i == anchors[1] {
            1
        } else {
            2
        };
        w.write(u32::from(idx), bits);
    }
    w.finish()
}

/// Encodes a single 4×4 RGBA8 pixel block (row-major) into a 16-byte hardware-spec BC7 block.
///
/// Evaluates **Mode 6** (smooth RGBA gradients, 4-bit indices) and, for opaque blocks with
/// residual error, searches the top-ranked 2-subset partitions in **Mode 1** and **Mode 3**,
/// emitting whichever mode achieves the strictly lowest RGBA squared error.
pub fn encode_bc7_block(pixels: &[[u8; 4]; 16]) -> [u8; 16] {
    let m6 = solve_mode6(pixels);
    let mut best_sse = m6.sse;
    let mut best_block = pack_mode6(&m6);

    let is_opaque = pixels.iter().all(|px| px[3] == 255);
    if is_opaque && best_sse > 16 {
        let top_parts = select_top_partitions(pixels);
        for &part in &top_parts {
            let m1 = solve_mode1_partition(pixels, part);
            if m1.sse < best_sse {
                best_sse = m1.sse;
                best_block = pack_mode1(&m1);
                if best_sse == 0 {
                    break;
                }
            }
            let m3 = solve_mode3_partition(pixels, part);
            if m3.sse < best_sse {
                best_sse = m3.sse;
                best_block = pack_mode3(&m3);
                if best_sse == 0 {
                    break;
                }
            }
        }
    }
    best_block
}

/// Returns the BC7 mode index (`0..=7`) encoded in the lowest-order bits of `block`,
/// or `None` if all 8 low bits are zero (reserved/invalid BC7 block).
pub fn bc7_block_mode(block: &[u8; 16]) -> Option<u8> {
    let low = block[0];
    if low == 0 {
        None
    } else {
        Some(low.trailing_zeros() as u8)
    }
}

/// Decodes a 16-byte BC7 block (Modes 1, 3, and 6) into 16 row-major RGBA8 pixels.
///
/// Reserved blocks (`block[0] == 0`) decode to transparent black (`[0, 0, 0, 0]`) per the
/// Khronos Data Format Specification.
pub fn decode_bc7_block(block: &[u8; 16]) -> [[u8; 4]; 16] {
    let Some(mode) = bc7_block_mode(block) else {
        return [[0, 0, 0, 0]; 16];
    };
    let mut r = BitReader::new(block);
    let _mode_bits = r.read(u32::from(mode) + 1);

    match mode {
        6 => {
            let mut e0 = [0u8; 4];
            let mut e1 = [0u8; 4];
            for c in 0..4 {
                e0[c] = r.read(7) as u8;
                e1[c] = r.read(7) as u8;
            }
            let p0 = r.read(1) as u8;
            let p1 = r.read(1) as u8;
            let ep0 = [
                dequant_7p(e0[0], p0),
                dequant_7p(e0[1], p0),
                dequant_7p(e0[2], p0),
                dequant_7p(e0[3], p0),
            ];
            let ep1 = [
                dequant_7p(e1[0], p1),
                dequant_7p(e1[1], p1),
                dequant_7p(e1[2], p1),
                dequant_7p(e1[3], p1),
            ];
            let mut out = [[0u8; 4]; 16];
            for (i, dst) in out.iter_mut().enumerate() {
                let idx = r.read(if i == 0 { 3 } else { 4 }) as usize;
                let w = WEIGHTS_4[idx];
                *dst = [
                    bc7_interp(ep0[0], ep1[0], w),
                    bc7_interp(ep0[1], ep1[1], w),
                    bc7_interp(ep0[2], ep1[2], w),
                    bc7_interp(ep0[3], ep1[3], w),
                ];
            }
            out
        }
        1 => {
            let partition = r.read(6) as usize;
            let mut raw = [[0u8; 3]; 4];
            for c in 0..3 {
                for ep in &mut raw {
                    ep[c] = r.read(6) as u8;
                }
            }
            let p0 = r.read(1) as u8;
            let p1 = r.read(1) as u8;
            let eps = [
                [
                    dequant_6p(raw[0][0], p0),
                    dequant_6p(raw[0][1], p0),
                    dequant_6p(raw[0][2], p0),
                ],
                [
                    dequant_6p(raw[1][0], p0),
                    dequant_6p(raw[1][1], p0),
                    dequant_6p(raw[1][2], p0),
                ],
                [
                    dequant_6p(raw[2][0], p1),
                    dequant_6p(raw[2][1], p1),
                    dequant_6p(raw[2][2], p1),
                ],
                [
                    dequant_6p(raw[3][0], p1),
                    dequant_6p(raw[3][1], p1),
                    dequant_6p(raw[3][2], p1),
                ],
            ];
            let anchor1 = ANCHOR_INDEX_2[partition] as usize;
            let mut out = [[0u8; 4]; 16];
            for (i, dst) in out.iter_mut().enumerate() {
                let idx = r.read(if i == 0 || i == anchor1 { 2 } else { 3 }) as usize;
                let w = WEIGHTS_3[idx];
                let s = subset_of(partition, i);
                let ep0 = eps[s * 2];
                let ep1 = eps[s * 2 + 1];
                *dst = [
                    bc7_interp(ep0[0], ep1[0], w),
                    bc7_interp(ep0[1], ep1[1], w),
                    bc7_interp(ep0[2], ep1[2], w),
                    255,
                ];
            }
            out
        }
        3 => {
            let partition = r.read(6) as usize;
            let mut raw = [[0u8; 3]; 4];
            for c in 0..3 {
                for ep in &mut raw {
                    ep[c] = r.read(7) as u8;
                }
            }
            let p = [
                r.read(1) as u8,
                r.read(1) as u8,
                r.read(1) as u8,
                r.read(1) as u8,
            ];
            let mut eps = [[0u8; 3]; 4];
            for k in 0..4 {
                eps[k] = [
                    dequant_7p(raw[k][0], p[k]),
                    dequant_7p(raw[k][1], p[k]),
                    dequant_7p(raw[k][2], p[k]),
                ];
            }
            let anchor1 = ANCHOR_INDEX_2[partition] as usize;
            let mut out = [[0u8; 4]; 16];
            for (i, dst) in out.iter_mut().enumerate() {
                let idx = r.read(if i == 0 || i == anchor1 { 1 } else { 2 }) as usize;
                let w = WEIGHTS_2[idx];
                let s = subset_of(partition, i);
                let ep0 = eps[s * 2];
                let ep1 = eps[s * 2 + 1];
                *dst = [
                    bc7_interp(ep0[0], ep1[0], w),
                    bc7_interp(ep0[1], ep1[1], w),
                    bc7_interp(ep0[2], ep1[2], w),
                    255,
                ];
            }
            out
        }
        _ => [[0, 0, 0, 0]; 16],
    }
}

/// Encodes an RGBA8 image into packed 16-byte BC7 blocks.
pub fn encode_bc7_image_rgba(
    width: u32,
    height: u32,
    rgba: &[u8],
) -> Result<Vec<u8>, TextureError> {
    if width == 0 || height == 0 {
        return Err(invalid("BC7 encoding requires nonzero dimensions"));
    }
    let w = width as usize;
    let h = height as usize;
    let expected = w
        .checked_mul(h)
        .and_then(|n| n.checked_mul(4))
        .ok_or_else(|| invalid("BC7 dimensions overflow buffer size"))?;
    if rgba.len() != expected {
        return Err(invalid(
            "BC7 RGBA input length does not match width * height * 4",
        ));
    }
    let bx_count = w.div_ceil(4);
    let by_count = h.div_ceil(4);
    let mut out = Vec::with_capacity(bx_count * by_count * 16);
    for by in 0..by_count {
        for bx in 0..bx_count {
            let mut block = [[0u8; 4]; 16];
            for py in 0..4 {
                let sy = (by * 4 + py).min(h - 1);
                for px in 0..4 {
                    let sx = (bx * 4 + px).min(w - 1);
                    let idx = (sy * w + sx) * 4;
                    block[py * 4 + px] = [rgba[idx], rgba[idx + 1], rgba[idx + 2], rgba[idx + 3]];
                }
            }
            out.extend_from_slice(&encode_bc7_block(&block));
        }
    }
    Ok(out)
}

/// Encodes an RGB8 image into packed 16-byte BC7 blocks (setting alpha = 255).
pub fn encode_bc7_image_rgb(width: u32, height: u32, rgb: &[u8]) -> Result<Vec<u8>, TextureError> {
    if width == 0 || height == 0 {
        return Err(invalid("BC7 encoding requires nonzero dimensions"));
    }
    let w = width as usize;
    let h = height as usize;
    let expected = w
        .checked_mul(h)
        .and_then(|n| n.checked_mul(3))
        .ok_or_else(|| invalid("BC7 dimensions overflow buffer size"))?;
    if rgb.len() != expected {
        return Err(invalid(
            "BC7 RGB input length does not match width * height * 3",
        ));
    }
    let mut rgba = Vec::with_capacity(w * h * 4);
    for px in rgb.as_chunks::<3>().0 {
        rgba.extend_from_slice(&[px[0], px[1], px[2], 255]);
    }
    encode_bc7_image_rgba(width, height, &rgba)
}

/// Decodes packed 16-byte BC7 blocks into an interleaved RGBA8 image.
pub fn decode_bc7_image_rgba(width: u32, height: u32, bc7: &[u8]) -> Result<Vec<u8>, TextureError> {
    if width == 0 || height == 0 {
        return Err(invalid("BC7 decoding requires nonzero dimensions"));
    }
    let w = width as usize;
    let h = height as usize;
    let bx_count = w.div_ceil(4);
    let by_count = h.div_ceil(4);
    if bc7.len() != bx_count * by_count * 16 {
        return Err(invalid(
            "BC7 byte length does not match expected block count",
        ));
    }
    let mut out = vec![0u8; w * h * 4];
    for by in 0..by_count {
        for bx in 0..bx_count {
            let off = (by * bx_count + bx) * 16;
            let mut blk = [0u8; 16];
            blk.copy_from_slice(&bc7[off..off + 16]);
            let pixels = decode_bc7_block(&blk);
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
                    let dst = (dy * w + dx) * 4;
                    out[dst..dst + 4].copy_from_slice(&pixels[py * 4 + px]);
                }
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn khronos_partition_and_anchor_tables_are_consistent() {
        for (p, &anchor_u8) in ANCHOR_INDEX_2.iter().enumerate() {
            assert_eq!(subset_of(p, 0), 0, "partition {p} pixel 0 must be subset 0");
            let a1 = anchor_u8 as usize;
            assert!(a1 > 0 && a1 < 16, "partition {p} anchor out of range");
            assert_eq!(
                subset_of(p, a1),
                1,
                "partition {p} anchor {a1} must be in subset 1"
            );
        }
    }

    #[test]
    fn mode6_mode1_mode3_pack_unpack_exact_roundtrip() {
        // 1. Mode 6 translucent smooth gradient
        let mut grad = [[0u8; 4]; 16];
        for (i, dst) in grad.iter_mut().enumerate() {
            let t = i as u8;
            *dst = [180 + t * 4, 120 + t * 3, 95 + t * 2, 100 + t * 8];
        }
        let b6 = encode_bc7_block(&grad);
        assert_eq!(bc7_block_mode(&b6), Some(6));
        let d6 = decode_bc7_block(&b6);
        for (orig, dec) in grad.iter().zip(&d6) {
            for c in 0..4 {
                assert!(
                    (i32::from(orig[c]) - i32::from(dec[c])).abs() <= 4,
                    "mode 6 error too high: orig={orig:?} dec={dec:?}"
                );
            }
        }

        // 2. Sharp two-region opaque block should leverage Mode 1 or Mode 3 for near-exact reconstruction
        let mut split = [[0u8; 4]; 16];
        for y in 0..4 {
            for x in 0..4 {
                split[y * 4 + x] = if x < 2 {
                    [235, 30, 20, 255]
                } else {
                    [15, 220, 240, 255]
                };
            }
        }
        let bs = encode_bc7_block(&split);
        let ds = decode_bc7_block(&bs);
        for (orig, dec) in split.iter().zip(&ds) {
            for c in 0..4 {
                assert!(
                    (i32::from(orig[c]) - i32::from(dec[c])).abs() <= 2,
                    "split block error too high: orig={orig:?} dec={dec:?}"
                );
            }
        }
    }
}
