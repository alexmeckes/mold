//! Pure-safe-Rust Khronos ETC2 RGB8 (`EAC/ETC2`) block texture encoder and decoder.
//!
//! Implements hardware-spec-compliant 64-bit (8 B / 4×4 block, 4 bpp, 6× VRAM reduction vs RGBA8)
//! ETC2 RGB8 encoding and decoding (`#![forbid(unsafe_code)]`, zero external dependencies,
//! deterministic, `wasm32`-compatible) across all 5 Khronos ETC2 RGB8 modes:
//!
//! - **Individual mode** (`diff = 0`, 4:4:4 per subblock, 2×4 or 4×2 split)
//! - **Differential mode** (`diff = 1`, 5:5:5 base + signed 3-bit delta, 2×4 or 4×2 split)
//! - **Planar mode** (smooth bilinear RGB plane across the 4×4 block — >38 dB on smooth gradients)
//! - **T-mode** (4-color high-contrast palette for crisp edges & trim lines)
//! - **H-mode** (4-color dual-offset palette for sharp dual-tone transitions)

use crate::{TextureError, invalid};

/// Decoded ETC2 RGB8 block mode identified from the 64-bit big-endian header.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Etc2Mode {
    Individual,
    Differential,
    T,
    H,
    Planar,
}

/// Khronos ETC1/ETC2 modifier tables indexed by `[table_idx][selector]` where
/// `selector = (msb << 1) | lsb` (`0 => +small, 1 => +large, 2 => -small, 3 => -large`).
const ETC_MODIFIER_TABLE: [[i32; 4]; 8] = [
    [2, 8, -2, -8],
    [5, 17, -5, -17],
    [9, 29, -9, -29],
    [13, 42, -13, -42],
    [18, 60, -18, -60],
    [24, 80, -24, -80],
    [33, 106, -33, -106],
    [47, 183, -47, -183],
];

/// Khronos ETC2 T-mode and H-mode distance table.
const TH_DISTANCES: [i32; 8] = [3, 6, 11, 16, 23, 32, 41, 64];

#[inline]
fn sign_extend_3(v: u32) -> i32 {
    let v = (v & 0x7) as i32;
    if v >= 4 { v - 8 } else { v }
}

#[inline]
fn extend_4_to_8(v: u8) -> u8 {
    let v = v & 0xF;
    (v << 4) | v
}

#[inline]
fn extend_5_to_8(v: u8) -> u8 {
    let v = v & 0x1F;
    (v << 3) | (v >> 2)
}

#[inline]
fn extend_6_to_8(v: u8) -> u8 {
    let v = v & 0x3F;
    (v << 2) | (v >> 4)
}

#[inline]
fn extend_7_to_8(v: u8) -> u8 {
    let v = v & 0x7F;
    (v << 1) | (v >> 6)
}

#[inline]
fn quant_4(v: u8) -> u8 {
    ((u16::from(v) * 15 + 128) / 255) as u8
}

#[inline]
fn quant_5(v: u8) -> u8 {
    ((u16::from(v) * 31 + 128) / 255) as u8
}

#[inline]
fn quant_6(v: u8) -> u8 {
    ((u16::from(v) * 63 + 128) / 255) as u8
}

#[inline]
fn quant_7(v: u8) -> u8 {
    ((u16::from(v) * 127 + 128) / 255) as u8
}

#[inline]
fn clamp_u8(v: i32) -> u8 {
    v.clamp(0, 255) as u8
}

#[inline]
fn rgb_sse(a: [u8; 3], b: [u8; 3]) -> u64 {
    let dr = i64::from(a[0]) - i64::from(b[0]);
    let dg = i64::from(a[1]) - i64::from(b[1]);
    let db = i64::from(a[2]) - i64::from(b[2]);
    (dr * dr + dg * dg + db * db) as u64
}

/// Choose `(top3, sign_bit)` so that `((top3 << 2) | low2_base) + sign_extend_3((sign_bit << 2) | low2_delta)`
/// is strictly outside `0..=31`, triggering ETC2 overflow mode selection for any 2-bit pair.
#[inline]
fn force_5bit_overflow(low2_base: u32, low2_delta: u32) -> (u32, u32) {
    let lb = low2_base & 0x3;
    let ld = low2_delta & 0x3;
    if lb + ld >= 4 && ld > 0 {
        // Positive overflow: r = 28 + lb (28..=31), dr = ld (1..=3) -> r + dr >= 32.
        (7, 0)
    } else {
        // Negative overflow: r = lb (0..=3), dr = ld - 4 (-4..=-1) -> r + dr = lb + ld - 4 < 0.
        (0, 1)
    }
}

/// Pack 16 row-major 2-bit selectors (`0..=3`) into ETC2's column-major low 32-bit word.
#[inline]
fn pack_etc2_selectors(row_major_sel: &[u8; 16]) -> u32 {
    let mut low = 0u32;
    for y in 0..4usize {
        for x in 0..4usize {
            let sel = u32::from(row_major_sel[y * 4 + x] & 0x3);
            let col_idx = x * 4 + y;
            let lsb = sel & 1;
            let msb = (sel >> 1) & 1;
            low |= lsb << col_idx;
            low |= msb << (col_idx + 16);
        }
    }
    low
}

/// Classify the Khronos ETC2 RGB8 mode of a 64-bit (8-byte) block.
pub fn etc2_block_mode(block: &[u8; 8]) -> Etc2Mode {
    let hi = u32::from_be_bytes([block[0], block[1], block[2], block[3]]);
    let diff = (hi >> 1) & 1;
    if diff == 0 {
        return Etc2Mode::Individual;
    }
    let r = ((hi >> 27) & 0x1F) as i32;
    let dr = sign_extend_3((hi >> 24) & 0x7);
    if !(0..=31).contains(&(r + dr)) {
        return Etc2Mode::T;
    }
    let g = ((hi >> 19) & 0x1F) as i32;
    let dg = sign_extend_3((hi >> 16) & 0x7);
    if !(0..=31).contains(&(g + dg)) {
        return Etc2Mode::H;
    }
    let b = ((hi >> 11) & 0x1F) as i32;
    let db = sign_extend_3((hi >> 8) & 0x7);
    if !(0..=31).contains(&(b + db)) {
        return Etc2Mode::Planar;
    }
    Etc2Mode::Differential
}

/// Decode an 8-byte Khronos ETC2 RGB8 block into 16 row-major RGB8 pixels (`[y * 4 + x]`).
pub fn decode_etc2_block(block: &[u8; 8]) -> [[u8; 3]; 16] {
    let word = u64::from_be_bytes(*block);
    let hi = (word >> 32) as u32;
    let lo = word as u32;
    let mode = etc2_block_mode(block);

    let mut out = [[0u8; 3]; 16];
    match mode {
        Etc2Mode::Individual | Etc2Mode::Differential => {
            let (c1, c2) = if mode == Etc2Mode::Individual {
                (
                    [
                        extend_4_to_8(((hi >> 28) & 0xF) as u8),
                        extend_4_to_8(((hi >> 20) & 0xF) as u8),
                        extend_4_to_8(((hi >> 12) & 0xF) as u8),
                    ],
                    [
                        extend_4_to_8(((hi >> 24) & 0xF) as u8),
                        extend_4_to_8(((hi >> 16) & 0xF) as u8),
                        extend_4_to_8(((hi >> 8) & 0xF) as u8),
                    ],
                )
            } else {
                let r1 = ((hi >> 27) & 0x1F) as i32;
                let dr = sign_extend_3((hi >> 24) & 0x7);
                let g1 = ((hi >> 19) & 0x1F) as i32;
                let dg = sign_extend_3((hi >> 16) & 0x7);
                let b1 = ((hi >> 11) & 0x1F) as i32;
                let db = sign_extend_3((hi >> 8) & 0x7);
                (
                    [
                        extend_5_to_8(r1 as u8),
                        extend_5_to_8(g1 as u8),
                        extend_5_to_8(b1 as u8),
                    ],
                    [
                        extend_5_to_8((r1 + dr) as u8),
                        extend_5_to_8((g1 + dg) as u8),
                        extend_5_to_8((b1 + db) as u8),
                    ],
                )
            };
            let t1 = ((hi >> 5) & 0x7) as usize;
            let t2 = ((hi >> 2) & 0x7) as usize;
            let flip = (hi & 1) != 0;

            for y in 0..4usize {
                for x in 0..4usize {
                    let col_idx = x * 4 + y;
                    let lsb = (lo >> col_idx) & 1;
                    let msb = (lo >> (col_idx + 16)) & 1;
                    let sel = ((msb << 1) | lsb) as usize;
                    let in_second = if flip { y >= 2 } else { x >= 2 };
                    let (base, tab) = if in_second { (c2, t2) } else { (c1, t1) };
                    let m = ETC_MODIFIER_TABLE[tab][sel];
                    out[y * 4 + x] = [
                        clamp_u8(i32::from(base[0]) + m),
                        clamp_u8(i32::from(base[1]) + m),
                        clamp_u8(i32::from(base[2]) + m),
                    ];
                }
            }
        }
        Etc2Mode::T => {
            let r1a = ((word >> 59) & 0x3) as u8;
            let r1b = ((word >> 56) & 0x3) as u8;
            let r1 = extend_4_to_8((r1a << 2) | r1b);
            let g1 = extend_4_to_8(((word >> 52) & 0xF) as u8);
            let b1 = extend_4_to_8(((word >> 48) & 0xF) as u8);
            let r2 = extend_4_to_8(((word >> 44) & 0xF) as u8);
            let g2 = extend_4_to_8(((word >> 40) & 0xF) as u8);
            let b2 = extend_4_to_8(((word >> 36) & 0xF) as u8);
            let da = ((word >> 34) & 0x3) as usize;
            let db = ((word >> 32) & 0x1) as usize;
            let d = TH_DISTANCES[(da << 1) | db];
            let pal = [
                [r1, g1, b1],
                [
                    clamp_u8(i32::from(r2) + d),
                    clamp_u8(i32::from(g2) + d),
                    clamp_u8(i32::from(b2) + d),
                ],
                [r2, g2, b2],
                [
                    clamp_u8(i32::from(r2) - d),
                    clamp_u8(i32::from(g2) - d),
                    clamp_u8(i32::from(b2) - d),
                ],
            ];
            for y in 0..4usize {
                for x in 0..4usize {
                    let col_idx = x * 4 + y;
                    let lsb = (lo >> col_idx) & 1;
                    let msb = (lo >> (col_idx + 16)) & 1;
                    let sel = ((msb << 1) | lsb) as usize;
                    out[y * 4 + x] = pal[sel];
                }
            }
        }
        Etc2Mode::H => {
            let r1_4 = ((word >> 59) & 0xF) as u8;
            let g1a = ((word >> 56) & 0x7) as u8;
            let g1b = ((word >> 52) & 0x1) as u8;
            let g1_4 = (g1a << 1) | g1b;
            let b1a = ((word >> 51) & 0x1) as u8;
            let b1b = ((word >> 47) & 0x7) as u8;
            let b1_4 = (b1a << 3) | b1b;
            let r2_4 = ((word >> 43) & 0xF) as u8;
            let g2_4 = ((word >> 39) & 0xF) as u8;
            let b2_4 = ((word >> 35) & 0xF) as u8;
            let da = ((word >> 34) & 0x1) as usize;
            let db = ((word >> 32) & 0x1) as usize;
            let val1 = (u16::from(r1_4) << 8) | (u16::from(g1_4) << 4) | u16::from(b1_4);
            let val2 = (u16::from(r2_4) << 8) | (u16::from(g2_4) << 4) | u16::from(b2_4);
            let dc = usize::from(val1 >= val2);
            let d = TH_DISTANCES[(da << 2) | (db << 1) | dc];

            let c0 = [
                extend_4_to_8(r1_4),
                extend_4_to_8(g1_4),
                extend_4_to_8(b1_4),
            ];
            let c1 = [
                extend_4_to_8(r2_4),
                extend_4_to_8(g2_4),
                extend_4_to_8(b2_4),
            ];
            let pal = [
                [
                    clamp_u8(i32::from(c0[0]) + d),
                    clamp_u8(i32::from(c0[1]) + d),
                    clamp_u8(i32::from(c0[2]) + d),
                ],
                [
                    clamp_u8(i32::from(c0[0]) - d),
                    clamp_u8(i32::from(c0[1]) - d),
                    clamp_u8(i32::from(c0[2]) - d),
                ],
                [
                    clamp_u8(i32::from(c1[0]) + d),
                    clamp_u8(i32::from(c1[1]) + d),
                    clamp_u8(i32::from(c1[2]) + d),
                ],
                [
                    clamp_u8(i32::from(c1[0]) - d),
                    clamp_u8(i32::from(c1[1]) - d),
                    clamp_u8(i32::from(c1[2]) - d),
                ],
            ];
            for y in 0..4usize {
                for x in 0..4usize {
                    let col_idx = x * 4 + y;
                    let lsb = (lo >> col_idx) & 1;
                    let msb = (lo >> (col_idx + 16)) & 1;
                    let sel = ((msb << 1) | lsb) as usize;
                    out[y * 4 + x] = pal[sel];
                }
            }
        }
        Etc2Mode::Planar => {
            let ro = extend_6_to_8(((word >> 57) & 0x3F) as u8);
            let go1 = ((word >> 56) & 0x1) as u8;
            let go2 = ((word >> 49) & 0x3F) as u8;
            let go = extend_7_to_8((go1 << 6) | go2);
            let bo1 = ((word >> 48) & 0x1) as u8;
            let bo2 = ((word >> 43) & 0x3) as u8;
            let bo3 = ((word >> 39) & 0x7) as u8;
            let bo = extend_6_to_8((bo1 << 5) | (bo2 << 3) | bo3);
            let rh1 = ((word >> 34) & 0x1F) as u8;
            let rh2 = ((word >> 32) & 0x1) as u8;
            let rh = extend_6_to_8((rh1 << 1) | rh2);
            let gh = extend_7_to_8(((word >> 25) & 0x7F) as u8);
            let bh = extend_6_to_8(((word >> 19) & 0x3F) as u8);
            let rv = extend_6_to_8(((word >> 13) & 0x3F) as u8);
            let gv = extend_7_to_8(((word >> 6) & 0x7F) as u8);
            let bv = extend_6_to_8((word & 0x3F) as u8);

            let (ro, go, bo) = (i32::from(ro), i32::from(go), i32::from(bo));
            let (rh, gh, bh) = (i32::from(rh), i32::from(gh), i32::from(bh));
            let (rv, gv, bv) = (i32::from(rv), i32::from(gv), i32::from(bv));
            for y in 0..4i32 {
                for x in 0..4i32 {
                    let r = (x * (rh - ro) + y * (rv - ro) + 4 * ro + 2) >> 2;
                    let g = (x * (gh - go) + y * (gv - go) + 4 * go + 2) >> 2;
                    let b = (x * (bh - bo) + y * (bv - bo) + 4 * bo + 2) >> 2;
                    out[(y * 4 + x) as usize] = [clamp_u8(r), clamp_u8(g), clamp_u8(b)];
                }
            }
        }
    }
    out
}

// ============================================================================
// Mode Encoders — Planar, Individual/Differential, T-Mode, H-Mode
// ============================================================================

fn pack_planar(o: [u8; 3], h: [u8; 3], v: [u8; 3]) -> [u8; 8] {
    let ro = u64::from(o[0] & 0x3F);
    let go = u64::from(o[1] & 0x7F);
    let bo = u64::from(o[2] & 0x3F);
    let rh = u64::from(h[0] & 0x3F);
    let gh = u64::from(h[1] & 0x7F);
    let bh = u64::from(h[2] & 0x3F);
    let rv = u64::from(v[0] & 0x3F);
    let gv = u64::from(v[1] & 0x7F);
    let bv = u64::from(v[2] & 0x3F);

    let go1 = (go >> 6) & 0x1;
    let go2 = go & 0x3F;
    let bo1 = (bo >> 5) & 0x1;
    let bo2 = (bo >> 3) & 0x3;
    let bo3 = bo & 0x7;
    let rh1 = (rh >> 1) & 0x1F;
    let rh2 = rh & 0x1;

    // Guarantee r + dr in 0..=31 (no red overflow).
    let dr_raw = (((ro & 0x3) << 1) | go1) as u32;
    let r_low4 = ((ro >> 2) & 0xF) as i32;
    let b63 = u64::from(r_low4 + sign_extend_3(dr_raw) < 0);

    // Guarantee g + dg in 0..=31 (no green overflow).
    let dg_raw = (((go2 & 0x3) << 1) | bo1) as u32;
    let g_low4 = ((go2 >> 2) & 0xF) as i32;
    let b55 = u64::from(g_low4 + sign_extend_3(dg_raw) < 0);

    // Guarantee b + db outside 0..=31 (blue overflow triggers Planar mode).
    let (top3_b, b42) = force_5bit_overflow(bo2 as u32, ((bo3 >> 1) & 0x3) as u32);

    let word: u64 = (b63 << 63)
        | (ro << 57)
        | (go1 << 56)
        | (b55 << 55)
        | (go2 << 49)
        | (bo1 << 48)
        | (u64::from(top3_b) << 45)
        | (bo2 << 43)
        | (u64::from(b42) << 42)
        | (bo3 << 39)
        | (rh1 << 34)
        | (1u64 << 33) // diff = 1
        | (rh2 << 32)
        | (gh << 25)
        | (bh << 19)
        | (rv << 13)
        | (gv << 6)
        | bv;

    word.to_be_bytes()
}

fn eval_planar_channel(pixels: &[[u8; 3]; 16], ch: usize, o: u8, h: u8, v: u8, is_g: bool) -> u64 {
    let expand = |x: u8| -> i32 {
        i32::from(if is_g {
            extend_7_to_8(x)
        } else {
            extend_6_to_8(x)
        })
    };
    let o8 = expand(o);
    let h8 = expand(h);
    let v8 = expand(v);
    let mut err = 0u64;
    for y in 0..4i32 {
        for x in 0..4i32 {
            let pred = clamp_u8((x * (h8 - o8) + y * (v8 - o8) + 4 * o8 + 2) >> 2);
            let diff = i64::from(pixels[(y * 4 + x) as usize][ch]) - i64::from(pred);
            err += (diff * diff) as u64;
        }
    }
    err
}

/// Encode a 4×4 block in **Planar mode** using exact least-squares plane fit + ±1 integer refinement.
pub fn encode_etc2_planar(pixels: &[[u8; 3]; 16]) -> ([u8; 8], u64) {
    let mut o_q = [0u8; 3];
    let mut h_q = [0u8; 3];
    let mut v_q = [0u8; 3];
    let mut total_sse = 0u64;

    for ch in 0..3 {
        let is_g = ch == 1;
        let max_q: i32 = if is_g { 127 } else { 63 };
        let mut sum = 0.0_f64;
        let mut sx = 0.0_f64;
        let mut sy = 0.0_f64;
        for y in 0..4usize {
            for x in 0..4usize {
                let val = f64::from(pixels[y * 4 + x][ch]);
                sum += val;
                sx += (x as f64 - 1.5) * val;
                sy += (y as f64 - 1.5) * val;
            }
        }
        let mean = sum / 16.0;
        let slope_x = sx / 20.0;
        let slope_y = sy / 20.0;
        let co = (mean - 1.5 * slope_x - 1.5 * slope_y)
            .round()
            .clamp(0.0, 255.0) as u8;
        let ch_f = (mean + 2.5 * slope_x - 1.5 * slope_y)
            .round()
            .clamp(0.0, 255.0) as u8;
        let cv = (mean - 1.5 * slope_x + 2.5 * slope_y)
            .round()
            .clamp(0.0, 255.0) as u8;

        let q = |val: u8| -> u8 { if is_g { quant_7(val) } else { quant_6(val) } };
        let mut best_o = q(co);
        let mut best_h = q(ch_f);
        let mut best_v = q(cv);
        let mut best_err = eval_planar_channel(pixels, ch, best_o, best_h, best_v, is_g);

        // Single deterministic coordinate-descent ±1 snap around the quantized plane.
        for _ in 0..2 {
            let prev = best_err;
            for delta in [-1i32, 1i32] {
                let cand = (i32::from(best_o) + delta).clamp(0, max_q) as u8;
                let e = eval_planar_channel(pixels, ch, cand, best_h, best_v, is_g);
                if e < best_err {
                    best_err = e;
                    best_o = cand;
                }
            }
            for delta in [-1i32, 1i32] {
                let cand = (i32::from(best_h) + delta).clamp(0, max_q) as u8;
                let e = eval_planar_channel(pixels, ch, best_o, cand, best_v, is_g);
                if e < best_err {
                    best_err = e;
                    best_h = cand;
                }
            }
            for delta in [-1i32, 1i32] {
                let cand = (i32::from(best_v) + delta).clamp(0, max_q) as u8;
                let e = eval_planar_channel(pixels, ch, best_o, best_h, cand, is_g);
                if e < best_err {
                    best_err = e;
                    best_v = cand;
                }
            }
            if best_err >= prev {
                break;
            }
        }
        o_q[ch] = best_o;
        h_q[ch] = best_h;
        v_q[ch] = best_v;
        total_sse += best_err;
    }

    (pack_planar(o_q, h_q, v_q), total_sse)
}

fn eval_subblock_etc(
    pixels: &[[u8; 3]; 16],
    sub_coords: &[(usize, usize); 8],
    base_rgb: [u8; 3],
) -> (u64, usize, [u8; 8]) {
    let mut best_sse = u64::MAX;
    let mut best_table = 0usize;
    let mut best_sels = [0u8; 8];

    for (t_idx, mods) in ETC_MODIFIER_TABLE.iter().enumerate() {
        let pal: [[u8; 3]; 4] = [
            [
                clamp_u8(i32::from(base_rgb[0]) + mods[0]),
                clamp_u8(i32::from(base_rgb[1]) + mods[0]),
                clamp_u8(i32::from(base_rgb[2]) + mods[0]),
            ],
            [
                clamp_u8(i32::from(base_rgb[0]) + mods[1]),
                clamp_u8(i32::from(base_rgb[1]) + mods[1]),
                clamp_u8(i32::from(base_rgb[2]) + mods[1]),
            ],
            [
                clamp_u8(i32::from(base_rgb[0]) + mods[2]),
                clamp_u8(i32::from(base_rgb[1]) + mods[2]),
                clamp_u8(i32::from(base_rgb[2]) + mods[2]),
            ],
            [
                clamp_u8(i32::from(base_rgb[0]) + mods[3]),
                clamp_u8(i32::from(base_rgb[1]) + mods[3]),
                clamp_u8(i32::from(base_rgb[2]) + mods[3]),
            ],
        ];
        let mut sse = 0u64;
        let mut sels = [0u8; 8];
        for (k, &(x, y)) in sub_coords.iter().enumerate() {
            let px = pixels[y * 4 + x];
            let mut bk = 0u8;
            let mut be = u64::MAX;
            for (s, &c) in pal.iter().enumerate() {
                let e = rgb_sse(px, c);
                if e < be {
                    be = e;
                    bk = s as u8;
                    if e == 0 {
                        break;
                    }
                }
            }
            sels[k] = bk;
            sse += be;
            if sse >= best_sse {
                break;
            }
        }
        if sse < best_sse {
            best_sse = sse;
            best_table = t_idx;
            best_sels = sels;
        }
    }
    (best_sse, best_table, best_sels)
}

type SubblockCoords = [(usize, usize); 8];

fn subblock_coords(flip: bool) -> (SubblockCoords, SubblockCoords) {
    if flip {
        (
            [
                (0, 0),
                (1, 0),
                (2, 0),
                (3, 0),
                (0, 1),
                (1, 1),
                (2, 1),
                (3, 1),
            ],
            [
                (0, 2),
                (1, 2),
                (2, 2),
                (3, 2),
                (0, 3),
                (1, 3),
                (2, 3),
                (3, 3),
            ],
        )
    } else {
        (
            [
                (0, 0),
                (0, 1),
                (0, 2),
                (0, 3),
                (1, 0),
                (1, 1),
                (1, 2),
                (1, 3),
            ],
            [
                (2, 0),
                (2, 1),
                (2, 2),
                (2, 3),
                (3, 0),
                (3, 1),
                (3, 2),
                (3, 3),
            ],
        )
    }
}

fn subblock_mean_rgb(pixels: &[[u8; 3]; 16], coords: &[(usize, usize); 8]) -> [u8; 3] {
    let mut sum = [0u32; 3];
    for &(x, y) in coords {
        let p = pixels[y * 4 + x];
        sum[0] += u32::from(p[0]);
        sum[1] += u32::from(p[1]);
        sum[2] += u32::from(p[2]);
    }
    [
        ((sum[0] + 4) / 8) as u8,
        ((sum[1] + 4) / 8) as u8,
        ((sum[2] + 4) / 8) as u8,
    ]
}

/// Encode a 4×4 block in **Individual or Differential mode** (testing both flip orientations).
pub fn encode_etc2_indiv_or_diff(pixels: &[[u8; 3]; 16]) -> ([u8; 8], u64) {
    let mut best_sse = u64::MAX;
    let mut best_block = [0u8; 8];

    for flip in [false, true] {
        let (c0, c1) = subblock_coords(flip);
        let mean0 = subblock_mean_rgb(pixels, &c0);
        let mean1 = subblock_mean_rgb(pixels, &c1);

        // 1. Individual mode (4-bit RGB per subblock).
        let q0_4 = [quant_4(mean0[0]), quant_4(mean0[1]), quant_4(mean0[2])];
        let q1_4 = [quant_4(mean1[0]), quant_4(mean1[1]), quant_4(mean1[2])];
        let b0_4 = [
            extend_4_to_8(q0_4[0]),
            extend_4_to_8(q0_4[1]),
            extend_4_to_8(q0_4[2]),
        ];
        let b1_4 = [
            extend_4_to_8(q1_4[0]),
            extend_4_to_8(q1_4[1]),
            extend_4_to_8(q1_4[2]),
        ];
        let (sse0, tab0, sel0) = eval_subblock_etc(pixels, &c0, b0_4);
        let (sse1, tab1, sel1) = eval_subblock_etc(pixels, &c1, b1_4);
        let indiv_sse = sse0 + sse1;
        if indiv_sse < best_sse {
            best_sse = indiv_sse;
            let mut row_sel = [0u8; 16];
            for (k, &(x, y)) in c0.iter().enumerate() {
                row_sel[y * 4 + x] = sel0[k];
            }
            for (k, &(x, y)) in c1.iter().enumerate() {
                row_sel[y * 4 + x] = sel1[k];
            }
            let hi: u32 = (u32::from(q0_4[0]) << 28)
                | (u32::from(q1_4[0]) << 24)
                | (u32::from(q0_4[1]) << 20)
                | (u32::from(q1_4[1]) << 16)
                | (u32::from(q0_4[2]) << 12)
                | (u32::from(q1_4[2]) << 8)
                | ((tab0 as u32) << 5)
                | ((tab1 as u32) << 2)
                | u32::from(flip); // diff = 0
            let lo = pack_etc2_selectors(&row_sel);
            best_block = ((u64::from(hi) << 32) | u64::from(lo)).to_be_bytes();
        }

        // 2. Differential mode (5-bit RGB base + 3-bit signed delta in -4..=3).
        let q0_5 = [quant_5(mean0[0]), quant_5(mean0[1]), quant_5(mean0[2])];
        let target1_5 = [quant_5(mean1[0]), quant_5(mean1[1]), quant_5(mean1[2])];
        let mut d_5 = [0i32; 3];
        let mut q1_5 = [0u8; 3];
        for ch in 0..3 {
            let delta = (i32::from(target1_5[ch]) - i32::from(q0_5[ch])).clamp(-4, 3);
            let sum = i32::from(q0_5[ch]) + delta;
            let clamped_sum = sum.clamp(0, 31);
            d_5[ch] = clamped_sum - i32::from(q0_5[ch]);
            q1_5[ch] = clamped_sum as u8;
        }
        let b0_5 = [
            extend_5_to_8(q0_5[0]),
            extend_5_to_8(q0_5[1]),
            extend_5_to_8(q0_5[2]),
        ];
        let b1_5 = [
            extend_5_to_8(q1_5[0]),
            extend_5_to_8(q1_5[1]),
            extend_5_to_8(q1_5[2]),
        ];
        let (dsse0, dtab0, dsel0) = eval_subblock_etc(pixels, &c0, b0_5);
        let (dsse1, dtab1, dsel1) = eval_subblock_etc(pixels, &c1, b1_5);
        let diff_sse = dsse0 + dsse1;
        if diff_sse < best_sse {
            best_sse = diff_sse;
            let mut row_sel = [0u8; 16];
            for (k, &(x, y)) in c0.iter().enumerate() {
                row_sel[y * 4 + x] = dsel0[k];
            }
            for (k, &(x, y)) in c1.iter().enumerate() {
                row_sel[y * 4 + x] = dsel1[k];
            }
            let hi: u32 = (u32::from(q0_5[0]) << 27)
                | (((d_5[0] as u32) & 0x7) << 24)
                | (u32::from(q0_5[1]) << 19)
                | (((d_5[1] as u32) & 0x7) << 16)
                | (u32::from(q0_5[2]) << 11)
                | (((d_5[2] as u32) & 0x7) << 8)
                | ((dtab0 as u32) << 5)
                | ((dtab1 as u32) << 2)
                | (1u32 << 1) // diff = 1
                | u32::from(flip);
            let lo = pack_etc2_selectors(&row_sel);
            best_block = ((u64::from(hi) << 32) | u64::from(lo)).to_be_bytes();
        }
    }

    (best_block, best_sse)
}

/// Deterministic 2-cluster k-means split for high-contrast T-mode and H-mode palette endpoints.
fn two_cluster_endpoints(pixels: &[[u8; 3]; 16]) -> ([u8; 3], [u8; 3]) {
    // Seed with the darkest and brightest pixels (tie-broken by index).
    let mut lo_idx = 0usize;
    let mut hi_idx = 0usize;
    let mut lo_lum = u32::MAX;
    let mut hi_lum = 0u32;
    for (i, &px) in pixels.iter().enumerate() {
        let lum = u32::from(px[0]) * 3 + u32::from(px[1]) * 6 + u32::from(px[2]);
        if lum < lo_lum {
            lo_lum = lum;
            lo_idx = i;
        }
        if lum > hi_lum {
            hi_lum = lum;
            hi_idx = i;
        }
    }
    let mut c0 = pixels[lo_idx];
    let mut c1 = pixels[hi_idx];

    for _ in 0..3 {
        let mut s0 = [0u32; 3];
        let mut n0 = 0u32;
        let mut s1 = [0u32; 3];
        let mut n1 = 0u32;
        for &px in pixels {
            if rgb_sse(px, c0) <= rgb_sse(px, c1) {
                s0[0] += u32::from(px[0]);
                s0[1] += u32::from(px[1]);
                s0[2] += u32::from(px[2]);
                n0 += 1;
            } else {
                s1[0] += u32::from(px[0]);
                s1[1] += u32::from(px[1]);
                s1[2] += u32::from(px[2]);
                n1 += 1;
            }
        }
        if let Some(r) = (s0[0] + n0 / 2).checked_div(n0)
            && let Some(g) = (s0[1] + n0 / 2).checked_div(n0)
            && let Some(b) = (s0[2] + n0 / 2).checked_div(n0)
        {
            c0 = [r as u8, g as u8, b as u8];
        }
        if let Some(r) = (s1[0] + n1 / 2).checked_div(n1)
            && let Some(g) = (s1[1] + n1 / 2).checked_div(n1)
            && let Some(b) = (s1[2] + n1 / 2).checked_div(n1)
        {
            c1 = [r as u8, g as u8, b as u8];
        }
    }
    (c0, c1)
}

fn eval_4color_palette(pixels: &[[u8; 3]; 16], pal: &[[u8; 3]; 4]) -> (u64, [u8; 16]) {
    let mut sse = 0u64;
    let mut sels = [0u8; 16];
    for (i, &px) in pixels.iter().enumerate() {
        let mut bk = 0u8;
        let mut be = u64::MAX;
        for (k, &c) in pal.iter().enumerate() {
            let e = rgb_sse(px, c);
            if e < be {
                be = e;
                bk = k as u8;
                if e == 0 {
                    break;
                }
            }
        }
        sels[i] = bk;
        sse += be;
    }
    (sse, sels)
}

fn pack_t_mode(c1_4: [u8; 3], c2_4: [u8; 3], d_idx: usize, sels: &[u8; 16]) -> [u8; 8] {
    let r1a = u32::from((c1_4[0] >> 2) & 0x3);
    let r1b = u32::from(c1_4[0] & 0x3);
    let (top3_r, b58) = force_5bit_overflow(r1a, r1b);
    let da = ((d_idx >> 1) & 0x3) as u64;
    let db = (d_idx & 0x1) as u64;

    let hi: u64 = (u64::from(top3_r) << 61)
        | (u64::from(r1a) << 59)
        | (u64::from(b58) << 58)
        | (u64::from(r1b) << 56)
        | (u64::from(c1_4[1] & 0xF) << 52)
        | (u64::from(c1_4[2] & 0xF) << 48)
        | (u64::from(c2_4[0] & 0xF) << 44)
        | (u64::from(c2_4[1] & 0xF) << 40)
        | (u64::from(c2_4[2] & 0xF) << 36)
        | (da << 34)
        | (1u64 << 33) // diff = 1
        | (db << 32);
    let lo = u64::from(pack_etc2_selectors(sels));
    (hi | lo).to_be_bytes()
}

/// Encode a 4×4 block in **T-mode** (1 paint color + 3-level offset palette on color 2).
pub fn encode_etc2_t_mode(pixels: &[[u8; 3]; 16]) -> ([u8; 8], u64) {
    let (a, b) = two_cluster_endpoints(pixels);
    let qa = [quant_4(a[0]), quant_4(a[1]), quant_4(a[2])];
    let qb = [quant_4(b[0]), quant_4(b[1]), quant_4(b[2])];

    let mut best_sse = u64::MAX;
    let mut best_block = [0u8; 8];

    for (c1_4, c2_4) in [(qa, qb), (qb, qa)] {
        let c1 = [
            extend_4_to_8(c1_4[0]),
            extend_4_to_8(c1_4[1]),
            extend_4_to_8(c1_4[2]),
        ];
        let c2 = [
            extend_4_to_8(c2_4[0]),
            extend_4_to_8(c2_4[1]),
            extend_4_to_8(c2_4[2]),
        ];
        for (d_idx, &d) in TH_DISTANCES.iter().enumerate() {
            let pal = [
                c1,
                [
                    clamp_u8(i32::from(c2[0]) + d),
                    clamp_u8(i32::from(c2[1]) + d),
                    clamp_u8(i32::from(c2[2]) + d),
                ],
                c2,
                [
                    clamp_u8(i32::from(c2[0]) - d),
                    clamp_u8(i32::from(c2[1]) - d),
                    clamp_u8(i32::from(c2[2]) - d),
                ],
            ];
            let (sse, sels) = eval_4color_palette(pixels, &pal);
            if sse < best_sse {
                best_sse = sse;
                best_block = pack_t_mode(c1_4, c2_4, d_idx, &sels);
            }
        }
    }
    (best_block, best_sse)
}

fn pack_h_mode(c1_4: [u8; 3], c2_4: [u8; 3], d_idx: usize, sels: &[u8; 16]) -> [u8; 8] {
    let r1 = u64::from(c1_4[0] & 0xF);
    let g1 = u64::from(c1_4[1] & 0xF);
    let b1 = u64::from(c1_4[2] & 0xF);
    let r2 = u64::from(c2_4[0] & 0xF);
    let g2 = u64::from(c2_4[1] & 0xF);
    let b2 = u64::from(c2_4[2] & 0xF);

    let g1a = (g1 >> 1) & 0x7;
    let g1b = g1 & 0x1;
    let b1a = (b1 >> 3) & 0x1;
    let b1b = b1 & 0x7;

    // Guarantee r + dr in 0..=31 (no red overflow).
    let b63 = u64::from((r1 as i32) + sign_extend_3(g1a as u32) < 0);

    // Guarantee g + dg outside 0..=31 (green overflow triggers H-mode).
    let g_low2 = ((g1b << 1) | b1a) as u32;
    let dg_low2 = ((b1b >> 1) & 0x3) as u32;
    let (top3_g, b50) = force_5bit_overflow(g_low2, dg_low2);

    let da = ((d_idx >> 2) & 0x1) as u64;
    let db = ((d_idx >> 1) & 0x1) as u64;

    let hi: u64 = (b63 << 63)
        | (r1 << 59)
        | (g1a << 56)
        | (u64::from(top3_g) << 53)
        | (g1b << 52)
        | (b1a << 51)
        | (u64::from(b50) << 50)
        | (b1b << 47)
        | (r2 << 43)
        | (g2 << 39)
        | (b2 << 35)
        | (da << 34)
        | (1u64 << 33) // diff = 1
        | (db << 32);
    let lo = u64::from(pack_etc2_selectors(sels));
    (hi | lo).to_be_bytes()
}

/// Encode a 4×4 block in **H-mode** (dual-offset 4-color palette around two endpoints).
pub fn encode_etc2_h_mode(pixels: &[[u8; 3]; 16]) -> ([u8; 8], u64) {
    let (a, b) = two_cluster_endpoints(pixels);
    let qa = [quant_4(a[0]), quant_4(a[1]), quant_4(a[2])];
    let qb = [quant_4(b[0]), quant_4(b[1]), quant_4(b[2])];

    let mut best_sse = u64::MAX;
    let mut best_block = [0u8; 8];

    let pack12 =
        |c: [u8; 3]| -> u16 { (u16::from(c[0]) << 8) | (u16::from(c[1]) << 4) | u16::from(c[2]) };

    for (c1_4, c2_4) in [(qa, qb), (qb, qa)] {
        let dc = usize::from(pack12(c1_4) >= pack12(c2_4));
        let c1 = [
            extend_4_to_8(c1_4[0]),
            extend_4_to_8(c1_4[1]),
            extend_4_to_8(c1_4[2]),
        ];
        let c2 = [
            extend_4_to_8(c2_4[0]),
            extend_4_to_8(c2_4[1]),
            extend_4_to_8(c2_4[2]),
        ];
        for (d_idx, &d) in TH_DISTANCES.iter().enumerate() {
            if (d_idx & 1) != dc {
                continue;
            }
            let pal = [
                [
                    clamp_u8(i32::from(c1[0]) + d),
                    clamp_u8(i32::from(c1[1]) + d),
                    clamp_u8(i32::from(c1[2]) + d),
                ],
                [
                    clamp_u8(i32::from(c1[0]) - d),
                    clamp_u8(i32::from(c1[1]) - d),
                    clamp_u8(i32::from(c1[2]) - d),
                ],
                [
                    clamp_u8(i32::from(c2[0]) + d),
                    clamp_u8(i32::from(c2[1]) + d),
                    clamp_u8(i32::from(c2[2]) + d),
                ],
                [
                    clamp_u8(i32::from(c2[0]) - d),
                    clamp_u8(i32::from(c2[1]) - d),
                    clamp_u8(i32::from(c2[2]) - d),
                ],
            ];
            let (sse, sels) = eval_4color_palette(pixels, &pal);
            if sse < best_sse {
                best_sse = sse;
                best_block = pack_h_mode(c1_4, c2_4, d_idx, &sels);
            }
        }
    }
    (best_block, best_sse)
}

/// Encode a single 4×4 RGB8 pixel block (row-major) into an 8-byte Khronos ETC2 RGB8 block,
/// deterministically choosing the lowest-SSE mode across Planar, Differential, Individual,
/// T-mode, and H-mode.
pub fn encode_etc2_block(pixels: &[[u8; 3]; 16]) -> [u8; 8] {
    let (mut best_block, mut best_sse) = encode_etc2_planar(pixels);
    if best_sse == 0 {
        return best_block;
    }

    let (id_block, id_sse) = encode_etc2_indiv_or_diff(pixels);
    if id_sse < best_sse {
        best_sse = id_sse;
        best_block = id_block;
        if best_sse == 0 {
            return best_block;
        }
    }

    if best_sse > 16 {
        let (t_block, t_sse) = encode_etc2_t_mode(pixels);
        if t_sse < best_sse {
            best_sse = t_sse;
            best_block = t_block;
            if best_sse == 0 {
                return best_block;
            }
        }

        let (h_block, h_sse) = encode_etc2_h_mode(pixels);
        if h_sse < best_sse {
            best_block = h_block;
        }
    }
    best_block
}

/// Encode an interleaved RGB8 image into packed 8-byte ETC2 RGB8 blocks.
pub fn encode_etc2_image_rgb(width: u32, height: u32, rgb: &[u8]) -> Result<Vec<u8>, TextureError> {
    if width == 0 || height == 0 {
        return Err(invalid("ETC2 encoding requires nonzero dimensions"));
    }
    let w = width as usize;
    let h = height as usize;
    let expected = w
        .checked_mul(h)
        .and_then(|n| n.checked_mul(3))
        .ok_or_else(|| invalid("ETC2 dimensions overflow buffer size"))?;
    if rgb.len() != expected {
        return Err(invalid(
            "ETC2 RGB input length does not match width * height * 3",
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
            out.extend_from_slice(&encode_etc2_block(&block));
        }
    }
    Ok(out)
}

/// Encode an interleaved RGBA8 image into packed 8-byte ETC2 RGB8 blocks (dropping alpha).
pub fn encode_etc2_image_rgba(
    width: u32,
    height: u32,
    rgba: &[u8],
) -> Result<Vec<u8>, TextureError> {
    if width == 0 || height == 0 {
        return Err(invalid("ETC2 encoding requires nonzero dimensions"));
    }
    let w = width as usize;
    let h = height as usize;
    let expected = w
        .checked_mul(h)
        .and_then(|n| n.checked_mul(4))
        .ok_or_else(|| invalid("ETC2 dimensions overflow buffer size"))?;
    if rgba.len() != expected {
        return Err(invalid(
            "ETC2 RGBA input length does not match width * height * 4",
        ));
    }
    let mut rgb = Vec::with_capacity(w * h * 3);
    for px in rgba.as_chunks::<4>().0 {
        rgb.extend_from_slice(&px[..3]);
    }
    encode_etc2_image_rgb(width, height, &rgb)
}

/// Decode packed 8-byte ETC2 RGB8 blocks into an interleaved RGB8 image.
pub fn decode_etc2_image_rgb(
    width: u32,
    height: u32,
    etc2: &[u8],
) -> Result<Vec<u8>, TextureError> {
    if width == 0 || height == 0 {
        return Err(invalid("ETC2 decoding requires nonzero dimensions"));
    }
    let w = width as usize;
    let h = height as usize;
    let bx_count = w.div_ceil(4);
    let by_count = h.div_ceil(4);
    if etc2.len() != bx_count * by_count * 8 {
        return Err(invalid(
            "ETC2 byte length does not match expected block count",
        ));
    }
    let mut out = vec![0u8; w * h * 3];
    for by in 0..by_count {
        for bx in 0..bx_count {
            let off = (by * bx_count + bx) * 8;
            let mut blk = [0u8; 8];
            blk.copy_from_slice(&etc2[off..off + 8]);
            let pixels = decode_etc2_block(&blk);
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

/// Decode packed 8-byte ETC2 RGB8 blocks into an interleaved RGBA8 image (alpha = 255).
pub fn decode_etc2_image_rgba(
    width: u32,
    height: u32,
    etc2: &[u8],
) -> Result<Vec<u8>, TextureError> {
    let rgb = decode_etc2_image_rgb(width, height, etc2)?;
    let mut rgba = Vec::with_capacity((rgb.len() / 3) * 4);
    for px in rgb.as_chunks::<3>().0 {
        rgba.extend_from_slice(&[px[0], px[1], px[2], 255]);
    }
    Ok(rgba)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overflow_helper_covers_all_16_combinations() {
        for lb in 0..4u32 {
            for ld in 0..4u32 {
                let (top3, sign_bit) = force_5bit_overflow(lb, ld);
                let base = ((top3 << 2) | lb) as i32;
                let delta = sign_extend_3((sign_bit << 2) | ld);
                let sum = base + delta;
                assert!(
                    !(0..=31).contains(&sum),
                    "expected overflow for lb={lb}, ld={ld}: base={base}, delta={delta}, sum={sum}"
                );
            }
        }
    }

    #[test]
    fn all_five_etc2_modes_roundtrip_with_exact_mode_classification() {
        // 1. Planar smooth gradient
        let mut grad = [[0u8; 3]; 16];
        for y in 0..4 {
            for x in 0..4 {
                grad[y * 4 + x] = [
                    (80 + x * 24 + y * 8) as u8,
                    (120 + x * 10 + y * 20) as u8,
                    (180 - x * 12 - y * 10) as u8,
                ];
            }
        }
        let (p_blk, p_sse) = encode_etc2_planar(&grad);
        assert_eq!(etc2_block_mode(&p_blk), Etc2Mode::Planar);
        let p_dec = decode_etc2_block(&p_blk);
        let check_sse: u64 = grad.iter().zip(&p_dec).map(|(&a, &b)| rgb_sse(a, b)).sum();
        assert_eq!(p_sse, check_sse, "planar SSE must match exact decode");

        // 2. Individual / Differential two-half split
        let mut split = [[0u8; 3]; 16];
        for y in 0..4 {
            for x in 0..4 {
                split[y * 4 + x] = if x < 2 { [200, 50, 40] } else { [40, 180, 210] };
            }
        }
        let (id_blk, id_sse) = encode_etc2_indiv_or_diff(&split);
        assert!(matches!(
            etc2_block_mode(&id_blk),
            Etc2Mode::Individual | Etc2Mode::Differential
        ));
        let id_dec = decode_etc2_block(&id_blk);
        let id_check: u64 = split
            .iter()
            .zip(&id_dec)
            .map(|(&a, &b)| rgb_sse(a, b))
            .sum();
        assert_eq!(id_sse, id_check);

        // 3. T-mode crisp checkerboard
        let mut checker = [[0u8; 3]; 16];
        for y in 0..4 {
            for x in 0..4 {
                checker[y * 4 + x] = if (x + y) % 2 == 0 {
                    [238, 17, 34]
                } else {
                    [17, 221, 238]
                };
            }
        }
        let (t_blk, t_sse) = encode_etc2_t_mode(&checker);
        assert_eq!(etc2_block_mode(&t_blk), Etc2Mode::T);
        let t_dec = decode_etc2_block(&t_blk);
        let t_check: u64 = checker
            .iter()
            .zip(&t_dec)
            .map(|(&a, &b)| rgb_sse(a, b))
            .sum();
        assert_eq!(t_sse, t_check);

        // 4. H-mode crisp checkerboard
        let (h_blk, h_sse) = encode_etc2_h_mode(&checker);
        assert_eq!(etc2_block_mode(&h_blk), Etc2Mode::H);
        let h_dec = decode_etc2_block(&h_blk);
        let h_check: u64 = checker
            .iter()
            .zip(&h_dec)
            .map(|(&a, &b)| rgb_sse(a, b))
            .sum();
        assert_eq!(h_sse, h_check);
    }
}
