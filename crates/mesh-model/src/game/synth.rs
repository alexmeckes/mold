//! Procedural PBR material synthesizer (albedo, metallic-roughness, detail normal, AO).
use super::*;

/// Built-in procedural PBR material presets evaluated seamlessly in 3D object space.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum MaterialPreset {
    #[default]
    PaintedMetal,
    BrushedMetal,
    WeatheredStone,
    WoodGrain,
    Concrete,
    ScifiPanel,
}

/// Optional directional/weathering top-coat layer composited over the base material preset.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TopCoatKind {
    Snow,
    Moss,
    Dust,
    RustStreaks,
}

/// Procedural 3D-projected PBR decal stamp styles.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum DecalKind {
    BoltRing,
    VentGrille,
    WarningStripe,
    CrackImpact,
    ScorchMark,
    CarvedRune,
    PanelSeam,
}

/// Parameters describing a single 3D-projected PBR decal stamp in object space.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct DecalSpec {
    pub kind: DecalKind,
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub radius: f32,
    pub rotation_deg: f32,
    pub depth: f32,
    pub opacity: f32,
    pub color: Option<[f32; 3]>,
    pub metallic: Option<f32>,
    pub roughness: Option<f32>,
}

impl Default for DecalSpec {
    fn default() -> Self {
        Self {
            kind: DecalKind::BoltRing,
            position: [0.0, 0.0, 0.0],
            normal: [0.0, 0.0, 1.0],
            radius: 0.25,
            rotation_deg: 0.0,
            depth: 0.5,
            opacity: 1.0,
            color: None,
            metallic: None,
            roughness: None,
        }
    }
}

/// Parameters controlling deterministic procedural PBR texture synthesis in UV0 space.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct MaterialSynthOptions {
    pub preset: MaterialPreset,
    pub resolution: u32,
    pub scale: f32,
    pub seed: u32,
    pub base_color: Option<[f32; 3]>,
    pub secondary_color: Option<[f32; 3]>,
    pub wear_amount: f32,
    pub grime_amount: f32,
    pub bump_strength: f32,
    pub roughness_bias: f32,
    pub ao_samples: u32,
    pub dilation_px: u32,
    pub top_coat: Option<TopCoatKind>,
    pub top_coat_amount: f32,
    pub top_coat_threshold: f32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub decals: Vec<DecalSpec>,
}

impl Default for MaterialSynthOptions {
    fn default() -> Self {
        Self {
            preset: MaterialPreset::PaintedMetal,
            resolution: 256,
            scale: 4.0,
            seed: 42,
            base_color: None,
            secondary_color: None,
            wear_amount: 0.45,
            grime_amount: 0.35,
            bump_strength: 0.35,
            roughness_bias: 0.0,
            ao_samples: 12,
            dilation_px: 4,
            top_coat: None,
            top_coat_amount: 0.5,
            top_coat_threshold: 0.45,
            decals: Vec::new(),
        }
    }
}

/// Synthesized glTF-compatible PBR PNG maps and rasterization statistics.
#[derive(Clone, Debug, PartialEq)]
pub struct SynthesizedMaterialMaps {
    pub preset: MaterialPreset,
    pub resolution: u32,
    pub albedo_png: Vec<u8>,
    pub metallic_roughness_png: Vec<u8>,
    pub normal_png: Vec<u8>,
    pub ao_png: Vec<u8>,
    pub coverage: f32,
    pub mean_ao: f32,
    pub mean_roughness: f32,
    pub mean_metallic: f32,
    pub rasterized_texels: usize,
}

#[derive(Clone, Copy)]
struct EvalContext {
    preset: MaterialPreset,
    scale: f64,
    seed: u32,
    base_color: Option<[f64; 3]>,
    secondary_color: Option<[f64; 3]>,
    wear_amount: f64,
    grime_amount: f64,
    roughness_bias: f64,
    top_coat: Option<TopCoatKind>,
    top_coat_amount: f64,
    top_coat_threshold: f64,
}

#[derive(Clone, Copy)]
struct PbrSample {
    albedo: [f64; 3],
    roughness: f64,
    metallic: f64,
    height: f64,
}

const GRAD3: [[f64; 3]; 16] = [
    [1.0, 1.0, 0.0],
    [-1.0, 1.0, 0.0],
    [1.0, -1.0, 0.0],
    [-1.0, -1.0, 0.0],
    [1.0, 0.0, 1.0],
    [-1.0, 0.0, 1.0],
    [1.0, 0.0, -1.0],
    [-1.0, 0.0, -1.0],
    [0.0, 1.0, 1.0],
    [0.0, -1.0, 1.0],
    [0.0, 1.0, -1.0],
    [0.0, -1.0, -1.0],
    [1.0, 1.0, 0.0],
    [-1.0, 1.0, 0.0],
    [0.0, -1.0, 1.0],
    [0.0, -1.0, -1.0],
];

#[inline]
fn sub64(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

#[inline]
fn add64(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

#[inline]
fn scale64(a: [f64; 3], s: f64) -> [f64; 3] {
    [a[0] * s, a[1] * s, a[2] * s]
}

#[inline]
fn normalize64(v: [f64; 3]) -> Option<[f64; 3]> {
    let len = dot(v, v).sqrt();
    if len.is_finite() && len > 1e-12 {
        Some([v[0] / len, v[1] / len, v[2] / len])
    } else {
        None
    }
}

#[inline]
fn orthonormal_basis(n: [f64; 3]) -> ([f64; 3], [f64; 3]) {
    let axis = if n[0].abs() < 0.9 {
        [1.0, 0.0, 0.0]
    } else {
        [0.0, 1.0, 0.0]
    };
    let u = normalize64(cross(axis, n)).unwrap_or([1.0, 0.0, 0.0]);
    let v = cross(n, u);
    (u, v)
}

#[inline]
fn float_to_u8(v: f64) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0).round() as u8
}

#[inline]
fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

#[inline]
fn lerp_rgb(a: [f64; 3], b: [f64; 3], t: f64) -> [f64; 3] {
    let t = t.clamp(0.0, 1.0);
    [
        lerp(a[0], b[0], t),
        lerp(a[1], b[1], t),
        lerp(a[2], b[2], t),
    ]
}

#[inline]
fn scale_rgb(c: [f64; 3], s: f64) -> [f64; 3] {
    [
        (c[0] * s).clamp(0.0, 1.0),
        (c[1] * s).clamp(0.0, 1.0),
        (c[2] * s).clamp(0.0, 1.0),
    ]
}

#[inline]
fn smoothstep(edge0: f64, edge1: f64, x: f64) -> f64 {
    let denom = edge1 - edge0;
    if denom.abs() <= 1e-12 {
        return if x >= edge1 { 1.0 } else { 0.0 };
    }
    let t = ((x - edge0) / denom).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[inline]
fn fade(t: f64) -> f64 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

#[inline]
fn mix_hash(mut h: u32) -> u32 {
    h ^= h >> 15;
    h = h.wrapping_mul(0x85EB_CA6B);
    h ^= h >> 13;
    h = h.wrapping_mul(0xC2B2_AE35);
    h ^= h >> 16;
    h
}

#[inline]
fn hash3_u32(ix: i32, iy: i32, iz: i32, seed: u32) -> u32 {
    mix_hash(
        (ix as u32).wrapping_mul(0x9E37_79B1)
            ^ (iy as u32).wrapping_mul(0x85EB_CA77)
            ^ (iz as u32).wrapping_mul(0xC2B2_AE3D)
            ^ seed.wrapping_mul(0x27D4_EB2F),
    )
}

#[inline]
fn hash3_f64(ix: i32, iy: i32, iz: i32, seed: u32) -> f64 {
    f64::from(hash3_u32(ix, iy, iz, seed)) * (1.0 / 4_294_967_296.0)
}

#[inline]
fn dot_grad(g: [f64; 3], dx: f64, dy: f64, dz: f64) -> f64 {
    g[0] * dx + g[1] * dy + g[2] * dz
}

#[inline]
fn noise3_cell_grads(x0: i32, y0: i32, z0: i32, seed: u32) -> [[f64; 3]; 8] {
    let x1 = x0.wrapping_add(1);
    let y1 = y0.wrapping_add(1);
    let z1 = z0.wrapping_add(1);

    let hs = seed.wrapping_mul(0x27D4_EB2F);
    let hx0 = (x0 as u32).wrapping_mul(0x9E37_79B1) ^ hs;
    let hx1 = (x1 as u32).wrapping_mul(0x9E37_79B1) ^ hs;
    let hy0 = (y0 as u32).wrapping_mul(0x85EB_CA77);
    let hy1 = (y1 as u32).wrapping_mul(0x85EB_CA77);
    let hz0 = (z0 as u32).wrapping_mul(0xC2B2_AE3D);
    let hz1 = (z1 as u32).wrapping_mul(0xC2B2_AE3D);

    let hy0z0 = hy0 ^ hz0;
    let hy1z0 = hy1 ^ hz0;
    let hy0z1 = hy0 ^ hz1;
    let hy1z1 = hy1 ^ hz1;

    [
        GRAD3[(mix_hash(hx0 ^ hy0z0) & 15) as usize],
        GRAD3[(mix_hash(hx1 ^ hy0z0) & 15) as usize],
        GRAD3[(mix_hash(hx0 ^ hy1z0) & 15) as usize],
        GRAD3[(mix_hash(hx1 ^ hy1z0) & 15) as usize],
        GRAD3[(mix_hash(hx0 ^ hy0z1) & 15) as usize],
        GRAD3[(mix_hash(hx1 ^ hy0z1) & 15) as usize],
        GRAD3[(mix_hash(hx0 ^ hy1z1) & 15) as usize],
        GRAD3[(mix_hash(hx1 ^ hy1z1) & 15) as usize],
    ]
}

#[inline]
fn eval_noise3_with_grads(fx: f64, fy: f64, fz: f64, g: &[[f64; 3]; 8]) -> f64 {
    let u = fade(fx);
    let v = fade(fy);
    let w = fade(fz);
    let fx1 = fx - 1.0;
    let fy1 = fy - 1.0;
    let fz1 = fz - 1.0;

    let n000 = dot_grad(g[0], fx, fy, fz);
    let n100 = dot_grad(g[1], fx1, fy, fz);
    let n010 = dot_grad(g[2], fx, fy1, fz);
    let n110 = dot_grad(g[3], fx1, fy1, fz);
    let n001 = dot_grad(g[4], fx, fy, fz1);
    let n101 = dot_grad(g[5], fx1, fy, fz1);
    let n011 = dot_grad(g[6], fx, fy1, fz1);
    let n111 = dot_grad(g[7], fx1, fy1, fz1);

    let nx00 = lerp(n000, n100, u);
    let nx10 = lerp(n010, n110, u);
    let nx01 = lerp(n001, n101, u);
    let nx11 = lerp(n011, n111, u);

    let nxy0 = lerp(nx00, nx10, v);
    let nxy1 = lerp(nx01, nx11, v);

    let raw = lerp(nxy0, nxy1, w);
    (0.5 + 0.7 * raw).clamp(0.0, 1.0)
}

/// Deterministic 3D gradient noise in `[0.0, 1.0]`.
#[inline]
fn noise3(p: [f64; 3], seed: u32) -> f64 {
    let x0 = p[0].floor() as i32;
    let y0 = p[1].floor() as i32;
    let z0 = p[2].floor() as i32;
    let fx = p[0] - f64::from(x0);
    let fy = p[1] - f64::from(y0);
    let fz = p[2] - f64::from(z0);
    let grads = noise3_cell_grads(x0, y0, z0, seed);
    eval_noise3_with_grads(fx, fy, fz, &grads)
}

/// Batched 5-point 3D gradient noise sharing corner gradient hashes across points in the same cell.
#[inline]
fn noise3_5(pts: &[[f64; 3]; 5], seed: u32) -> [f64; 5] {
    let x0 = pts[0][0].floor() as i32;
    let y0 = pts[0][1].floor() as i32;
    let z0 = pts[0][2].floor() as i32;
    let grads = noise3_cell_grads(x0, y0, z0, seed);
    let mut out = [0.0_f64; 5];
    out[0] = eval_noise3_with_grads(
        pts[0][0] - f64::from(x0),
        pts[0][1] - f64::from(y0),
        pts[0][2] - f64::from(z0),
        &grads,
    );
    for (slot, &p) in out[1..].iter_mut().zip(&pts[1..]) {
        let ix = p[0].floor() as i32;
        let iy = p[1].floor() as i32;
        let iz = p[2].floor() as i32;
        if ix == x0 && iy == y0 && iz == z0 {
            *slot = eval_noise3_with_grads(
                p[0] - f64::from(ix),
                p[1] - f64::from(iy),
                p[2] - f64::from(iz),
                &grads,
            );
        } else {
            *slot = noise3(p, seed);
        }
    }
    out
}

/// Multi-octave 3D fractional Brownian motion in `[0.0, 1.0]`.
#[inline]
fn fbm3<const OCTAVES: u32>(p: [f64; 3], seed: u32) -> f64 {
    let mut sum = 0.0;
    let mut amp = 0.5;
    let mut norm = 0.0;
    let mut freq = 1.0;
    for oct in 0..OCTAVES {
        let q = [p[0] * freq, p[1] * freq, p[2] * freq];
        let oct_seed = seed.wrapping_add(oct.wrapping_mul(0x9E37_79B9));
        sum += amp * noise3(q, oct_seed);
        norm += amp;
        freq *= 2.03;
        amp *= 0.5;
    }
    if norm > 0.0 {
        (sum / norm).clamp(0.0, 1.0)
    } else {
        0.5
    }
}

/// Batched 5-point multi-octave 3D fractional Brownian motion in `[0.0, 1.0]`.
#[inline]
fn fbm3_5<const OCTAVES: u32>(pts: &[[f64; 3]; 5], seed: u32) -> [f64; 5] {
    let mut sum = [0.0_f64; 5];
    let mut amp = 0.5;
    let mut norm = 0.0;
    let mut freq = 1.0;
    for oct in 0..OCTAVES {
        let q = [
            [pts[0][0] * freq, pts[0][1] * freq, pts[0][2] * freq],
            [pts[1][0] * freq, pts[1][1] * freq, pts[1][2] * freq],
            [pts[2][0] * freq, pts[2][1] * freq, pts[2][2] * freq],
            [pts[3][0] * freq, pts[3][1] * freq, pts[3][2] * freq],
            [pts[4][0] * freq, pts[4][1] * freq, pts[4][2] * freq],
        ];
        let oct_seed = seed.wrapping_add(oct.wrapping_mul(0x9E37_79B9));
        let n = noise3_5(&q, oct_seed);
        for (s, ni) in sum.iter_mut().zip(n) {
            *s += amp * ni;
        }
        norm += amp;
        freq *= 2.03;
        amp *= 0.5;
    }
    if norm > 0.0 {
        [
            (sum[0] / norm).clamp(0.0, 1.0),
            (sum[1] / norm).clamp(0.0, 1.0),
            (sum[2] / norm).clamp(0.0, 1.0),
            (sum[3] / norm).clamp(0.0, 1.0),
            (sum[4] / norm).clamp(0.0, 1.0),
        ]
    } else {
        [0.5; 5]
    }
}

/// All 27 neighbor cell offsets sorted by L1 distance (center, 6 faces, 12 edges, 8 corners)
/// so early cell bounds shrink `f1_sq`/`f2_sq` immediately and prune far cells bit-exactly.
const VORONOI_OFFSETS: [(i32, i32, i32); 27] = [
    (0, 0, 0),
    (-1, 0, 0),
    (1, 0, 0),
    (0, -1, 0),
    (0, 1, 0),
    (0, 0, -1),
    (0, 0, 1),
    (-1, -1, 0),
    (1, -1, 0),
    (-1, 1, 0),
    (1, 1, 0),
    (-1, 0, -1),
    (1, 0, -1),
    (-1, 0, 1),
    (1, 0, 1),
    (0, -1, -1),
    (0, 1, -1),
    (0, -1, 1),
    (0, 1, 1),
    (-1, -1, -1),
    (1, -1, -1),
    (-1, 1, -1),
    (1, 1, -1),
    (-1, -1, 1),
    (1, -1, 1),
    (-1, 1, 1),
    (1, 1, 1),
];

/// Deterministic 3D Worley/Voronoi cellular distances `(f1, f2 - f1)` with exact lower-bound pruning.
fn voronoi3(p: [f64; 3], seed: u32) -> (f64, f64) {
    let ix = p[0].floor() as i32;
    let iy = p[1].floor() as i32;
    let iz = p[2].floor() as i32;

    let seed_x = seed.wrapping_mul(0x27D4_EB2F);
    let seed_y = seed.wrapping_add(0x632B_E59B).wrapping_mul(0x27D4_EB2F);
    let seed_z = seed.wrapping_add(0x8CB9_2BA7).wrapping_mul(0x27D4_EB2F);

    let cx_arr = [ix.wrapping_sub(1), ix, ix.wrapping_add(1)];
    let cy_arr = [iy.wrapping_sub(1), iy, iy.wrapping_add(1)];
    let cz_arr = [iz.wrapping_sub(1), iz, iz.wrapping_add(1)];

    let hx_arr = cx_arr.map(|c| (c as u32).wrapping_mul(0x9E37_79B1));
    let hy_arr = cy_arr.map(|c| (c as u32).wrapping_mul(0x85EB_CA77));
    let hz_arr = cz_arr.map(|c| (c as u32).wrapping_mul(0xC2B2_AE3D));

    let bx_arr = cx_arr.map(|c| f64::from(c) + 0.1);
    let by_arr = cy_arr.map(|c| f64::from(c) + 0.1);
    let bz_arr = cz_arr.map(|c| f64::from(c) + 0.1);

    let dx_m = (p[0] - (f64::from(cx_arr[0]) + 0.9) - 1e-9).max(0.0);
    let dx_p = (bx_arr[2] - p[0] - 1e-9).max(0.0);
    let dy_m = (p[1] - (f64::from(cy_arr[0]) + 0.9) - 1e-9).max(0.0);
    let dy_p = (by_arr[2] - p[1] - 1e-9).max(0.0);
    let dz_m = (p[2] - (f64::from(cz_arr[0]) + 0.9) - 1e-9).max(0.0);
    let dz_p = (bz_arr[2] - p[2] - 1e-9).max(0.0);

    let min_dx_sq = [dx_m * dx_m, 0.0, dx_p * dx_p];
    let min_dy_sq = [dy_m * dy_m, 0.0, dy_p * dy_p];
    let min_dz_sq = [dz_m * dz_m, 0.0, dz_p * dz_p];

    let mut f1_sq = f64::INFINITY;
    let mut f2_sq = f64::INFINITY;
    for &(dx, dy, dz) in &VORONOI_OFFSETS {
        let xi = (dx + 1) as usize;
        let yi = (dy + 1) as usize;
        let zi = (dz + 1) as usize;
        if min_dx_sq[xi] + min_dy_sq[yi] + min_dz_sq[zi] >= f2_sq {
            continue;
        }
        let h_xyz = hx_arr[xi] ^ hy_arr[yi] ^ hz_arr[zi];
        let jx = f64::from(mix_hash(h_xyz ^ seed_x)) * (1.0 / 4_294_967_296.0);
        let jy = f64::from(mix_hash(h_xyz ^ seed_y)) * (1.0 / 4_294_967_296.0);
        let jz = f64::from(mix_hash(h_xyz ^ seed_z)) * (1.0 / 4_294_967_296.0);
        let px = bx_arr[xi] + 0.8 * jx;
        let py = by_arr[yi] + 0.8 * jy;
        let pz = bz_arr[zi] + 0.8 * jz;
        let ddx = px - p[0];
        let ddy = py - p[1];
        let ddz = pz - p[2];
        let d2 = ddx * ddx + ddy * ddy + ddz * ddz;
        if d2 < f1_sq {
            f2_sq = f1_sq;
            f1_sq = d2;
        } else if d2 < f2_sq {
            f2_sq = d2;
        }
    }
    let f1 = f1_sq.sqrt();
    let f2 = f2_sq.sqrt();
    (f1, (f2 - f1).max(0.0))
}

/// Batched 5-point 3D Voronoi sharing hashed cell points and lower-bound pruning across points
/// that lie in the same integer cell.
fn voronoi3_5(pts: &[[f64; 3]; 5], seed: u32, need_f2: bool) -> [(f64, f64); 5] {
    let ix = pts[0][0].floor() as i32;
    let iy = pts[0][1].floor() as i32;
    let iz = pts[0][2].floor() as i32;

    let mut same_indices = [0usize; 5];
    let mut same_len = 1usize;
    let mut out = [(0.0_f64, 0.0_f64); 5];
    let mut p_min = pts[0];
    let mut p_max = pts[0];

    for (i, &p) in pts.iter().enumerate().skip(1) {
        if p[0].floor() as i32 == ix && p[1].floor() as i32 == iy && p[2].floor() as i32 == iz {
            same_indices[same_len] = i;
            same_len += 1;
            p_min = [p_min[0].min(p[0]), p_min[1].min(p[1]), p_min[2].min(p[2])];
            p_max = [p_max[0].max(p[0]), p_max[1].max(p[1]), p_max[2].max(p[2])];
        } else {
            out[i] = voronoi3(p, seed);
        }
    }

    let seed_x = seed.wrapping_mul(0x27D4_EB2F);
    let seed_y = seed.wrapping_add(0x632B_E59B).wrapping_mul(0x27D4_EB2F);
    let seed_z = seed.wrapping_add(0x8CB9_2BA7).wrapping_mul(0x27D4_EB2F);

    let cx_arr = [ix.wrapping_sub(1), ix, ix.wrapping_add(1)];
    let cy_arr = [iy.wrapping_sub(1), iy, iy.wrapping_add(1)];
    let cz_arr = [iz.wrapping_sub(1), iz, iz.wrapping_add(1)];

    let hx_arr = cx_arr.map(|c| (c as u32).wrapping_mul(0x9E37_79B1));
    let hy_arr = cy_arr.map(|c| (c as u32).wrapping_mul(0x85EB_CA77));
    let hz_arr = cz_arr.map(|c| (c as u32).wrapping_mul(0xC2B2_AE3D));

    let bx_arr = cx_arr.map(|c| f64::from(c) + 0.1);
    let by_arr = cy_arr.map(|c| f64::from(c) + 0.1);
    let bz_arr = cz_arr.map(|c| f64::from(c) + 0.1);

    let dx_m = (p_min[0] - (f64::from(cx_arr[0]) + 0.9) - 1e-9).max(0.0);
    let dx_p = (bx_arr[2] - p_max[0] - 1e-9).max(0.0);
    let dy_m = (p_min[1] - (f64::from(cy_arr[0]) + 0.9) - 1e-9).max(0.0);
    let dy_p = (by_arr[2] - p_max[1] - 1e-9).max(0.0);
    let dz_m = (p_min[2] - (f64::from(cz_arr[0]) + 0.9) - 1e-9).max(0.0);
    let dz_p = (bz_arr[2] - p_max[2] - 1e-9).max(0.0);

    let min_dx_sq = [dx_m * dx_m, 0.0, dx_p * dx_p];
    let min_dy_sq = [dy_m * dy_m, 0.0, dy_p * dy_p];
    let min_dz_sq = [dz_m * dz_m, 0.0, dz_p * dz_p];

    let mut f1_sq = [f64::INFINITY; 5];
    let mut f2_sq = [f64::INFINITY; 5];
    let mut prune_bound = f64::INFINITY;

    for &(dx, dy, dz) in &VORONOI_OFFSETS {
        let xi = (dx + 1) as usize;
        let yi = (dy + 1) as usize;
        let zi = (dz + 1) as usize;
        if min_dx_sq[xi] + min_dy_sq[yi] + min_dz_sq[zi] >= prune_bound {
            continue;
        }
        let h_xyz = hx_arr[xi] ^ hy_arr[yi] ^ hz_arr[zi];
        let jx = f64::from(mix_hash(h_xyz ^ seed_x)) * (1.0 / 4_294_967_296.0);
        let jy = f64::from(mix_hash(h_xyz ^ seed_y)) * (1.0 / 4_294_967_296.0);
        let jz = f64::from(mix_hash(h_xyz ^ seed_z)) * (1.0 / 4_294_967_296.0);
        let px = bx_arr[xi] + 0.8 * jx;
        let py = by_arr[yi] + 0.8 * jy;
        let pz = bz_arr[zi] + 0.8 * jz;

        let mut next_bound = 0.0_f64;
        for &idx in &same_indices[..same_len] {
            let p = pts[idx];
            let ddx = px - p[0];
            let ddy = py - p[1];
            let ddz = pz - p[2];
            let d2 = ddx * ddx + ddy * ddy + ddz * ddz;
            if d2 < f1_sq[idx] {
                f2_sq[idx] = f1_sq[idx];
                f1_sq[idx] = d2;
            } else if d2 < f2_sq[idx] {
                f2_sq[idx] = d2;
            }
            let b = if need_f2 { f2_sq[idx] } else { f1_sq[idx] };
            next_bound = next_bound.max(b);
        }
        prune_bound = next_bound;
    }

    for &idx in &same_indices[..same_len] {
        let f1 = f1_sq[idx].sqrt();
        let edge = if need_f2 {
            (f2_sq[idx].sqrt() - f1).max(0.0)
        } else {
            0.0
        };
        out[idx] = (f1, edge);
    }
    out
}

#[inline]
fn texel_angle(x: u32, y: u32, seed: u32) -> f64 {
    let mut h =
        x.wrapping_mul(0x9E37_79B9) ^ y.wrapping_mul(0x85EB_CA6B) ^ seed.wrapping_mul(0x27D4_EB2F);
    h ^= h >> 13;
    h = h.wrapping_mul(0xC2B2_AE35);
    h ^= h >> 16;
    (f64::from(h) / f64::from(u32::MAX)) * std::f64::consts::TAU
}

#[inline]
fn worker_count() -> usize {
    std::thread::available_parallelism()
        .map(usize::from)
        .unwrap_or(1)
        .clamp(1, 16)
}

#[inline]
fn to_norm_pos(pos: [f64; 3], bbox_center: [f64; 3], inv_diag: f64) -> [f64; 3] {
    [
        (pos[0] - bbox_center[0]) * inv_diag,
        (pos[1] - bbox_center[1]) * inv_diag,
        (pos[2] - bbox_center[2]) * inv_diag,
    ]
}

#[derive(Clone, Copy)]
struct TexelHit {
    tri: u32,
    b0: f64,
    b1: f64,
    b2: f64,
}

impl TexelHit {
    const EMPTY: Self = Self {
        tri: u32::MAX,
        b0: 0.0,
        b1: 0.0,
        b2: 0.0,
    };
}

#[derive(Clone, Copy)]
struct SynthTriData {
    p0: [f64; 3],
    p1: [f64; 3],
    p2: [f64; 3],
    n_g: [f64; 3],
    basis_u: [f64; 3],
    basis_v: [f64; 3],
    ns0: [f64; 3],
    ns1: [f64; 3],
    ns2: [f64; 3],
    k: [f64; 3],
    tri_t: [f64; 3],
    tri_sign: f64,
    /// Bitmask of `prepared_decals` (up to 32) whose bounding volume and facing overlap this triangle.
    decal_mask: u32,
}

#[derive(Clone, Copy)]
struct RasterTri {
    uv0: [f64; 2],
    du1: f64,
    dv1: f64,
    du2: f64,
    dv2: f64,
    inv_denom: f64,
    x_min: usize,
    x_max: usize,
    y_min: usize,
    y_max: usize,
}

#[derive(Clone, Copy)]
struct BuildTri {
    p0: [f64; 3],
    e1: [f64; 3],
    e2: [f64; 3],
    min: [f64; 3],
    max: [f64; 3],
    centroid: [f64; 3],
    orig_idx: u32,
}

#[derive(Clone, Copy)]
struct BvhTri {
    p0: [f64; 3],
    e1: [f64; 3],
    e2: [f64; 3],
}

struct BvhNode {
    min: [f64; 3],
    max: [f64; 3],
    left_or_first: u32,
    right_or_count: u32,
    is_leaf: bool,
}

struct Bvh {
    nodes: Vec<BvhNode>,
    tris: Vec<BvhTri>,
}

impl Bvh {
    fn build(mut build_tris: Vec<BuildTri>) -> Self {
        let mut nodes = Vec::with_capacity(build_tris.len().saturating_mul(2).max(1));
        if !build_tris.is_empty() {
            let len = build_tris.len();
            Self::build_node(&mut nodes, &mut build_tris, 0, len, 0);
        }
        let tris = build_tris
            .into_iter()
            .map(|t| BvhTri {
                p0: t.p0,
                e1: t.e1,
                e2: t.e2,
            })
            .collect();
        Self { nodes, tris }
    }

    fn build_node(
        nodes: &mut Vec<BvhNode>,
        tris: &mut [BuildTri],
        start: usize,
        len: usize,
        depth: u32,
    ) -> u32 {
        let mut min = [f64::INFINITY; 3];
        let mut max = [f64::NEG_INFINITY; 3];
        let mut cmin = [f64::INFINITY; 3];
        let mut cmax = [f64::NEG_INFINITY; 3];
        for t in &tris[start..start + len] {
            for k in 0..3 {
                min[k] = min[k].min(t.min[k]);
                max[k] = max[k].max(t.max[k]);
                cmin[k] = cmin[k].min(t.centroid[k]);
                cmax[k] = cmax[k].max(t.centroid[k]);
            }
        }
        if len <= 4 || depth >= 48 {
            let idx = nodes.len() as u32;
            nodes.push(BvhNode {
                min,
                max,
                left_or_first: start as u32,
                right_or_count: len as u32,
                is_leaf: true,
            });
            return idx;
        }
        let ext = [cmax[0] - cmin[0], cmax[1] - cmin[1], cmax[2] - cmin[2]];
        let axis = if ext[0] >= ext[1] && ext[0] >= ext[2] {
            0
        } else if ext[1] >= ext[2] {
            1
        } else {
            2
        };
        let mid = len / 2;
        tris[start..start + len].select_nth_unstable_by(mid, |a, b| {
            a.centroid[axis]
                .total_cmp(&b.centroid[axis])
                .then_with(|| a.orig_idx.cmp(&b.orig_idx))
        });
        let idx = nodes.len() as u32;
        nodes.push(BvhNode {
            min,
            max,
            left_or_first: 0,
            right_or_count: 0,
            is_leaf: false,
        });
        let left = Self::build_node(nodes, tris, start, mid, depth + 1);
        let right = Self::build_node(nodes, tris, start + mid, len - mid, depth + 1);
        nodes[idx as usize].left_or_first = left;
        nodes[idx as usize].right_or_count = right;
        idx
    }

    fn closest_hit(&self, origin: [f64; 3], dir: [f64; 3], t_min: f64, t_max: f64) -> Option<f64> {
        if self.nodes.is_empty() {
            return None;
        }
        let par = [
            dir[0].abs() <= 1e-15,
            dir[1].abs() <= 1e-15,
            dir[2].abs() <= 1e-15,
        ];
        let inv_dir = [
            if par[0] { 0.0 } else { 1.0 / dir[0] },
            if par[1] { 0.0 } else { 1.0 / dir[1] },
            if par[2] { 0.0 } else { 1.0 / dir[2] },
        ];
        let neg = [inv_dir[0] < 0.0, inv_dir[1] < 0.0, inv_dir[2] < 0.0];
        if par[0] || par[1] || par[2] {
            self.closest_hit_par(origin, dir, inv_dir, par, neg, t_min, t_max)
        } else {
            self.closest_hit_fast(origin, dir, inv_dir, neg, t_min, t_max)
        }
    }

    fn closest_hit_fast(
        &self,
        origin: [f64; 3],
        dir: [f64; 3],
        inv_dir: [f64; 3],
        neg: [bool; 3],
        t_min: f64,
        t_max: f64,
    ) -> Option<f64> {
        let root = &self.nodes[0];
        aabb_hit_fast(root.min, root.max, origin, inv_dir, neg, t_min, t_max)?;

        let mut best_t = t_max;
        let mut hit_any = false;
        let mut stack = [(0u32, 0.0_f64); 64];
        let mut sp = 0usize;
        let mut curr = 0u32;

        loop {
            let node = &self.nodes[curr as usize];
            if node.is_leaf {
                let start = node.left_or_first as usize;
                let end = start + node.right_or_count as usize;
                for tri in &self.tris[start..end] {
                    if let Some(t) = intersect_tri(tri, origin, dir, t_min, best_t)
                        && (!hit_any || t < best_t)
                    {
                        best_t = t;
                        hit_any = true;
                    }
                }
            } else {
                let l_idx = node.left_or_first;
                let r_idx = node.right_or_count;
                let l_node = &self.nodes[l_idx as usize];
                let r_node = &self.nodes[r_idx as usize];
                let l_hit =
                    aabb_hit_fast(l_node.min, l_node.max, origin, inv_dir, neg, t_min, best_t);
                let r_hit =
                    aabb_hit_fast(r_node.min, r_node.max, origin, inv_dir, neg, t_min, best_t);
                match (l_hit, r_hit) {
                    (Some(lt), Some(rt)) => {
                        if lt <= rt {
                            if sp < stack.len() {
                                stack[sp] = (r_idx, rt);
                                sp += 1;
                            }
                            curr = l_idx;
                            continue;
                        } else {
                            if sp < stack.len() {
                                stack[sp] = (l_idx, lt);
                                sp += 1;
                            }
                            curr = r_idx;
                            continue;
                        }
                    }
                    (Some(_), None) => {
                        curr = l_idx;
                        continue;
                    }
                    (None, Some(_)) => {
                        curr = r_idx;
                        continue;
                    }
                    (None, None) => {}
                }
            }
            loop {
                if sp == 0 {
                    return hit_any.then_some(best_t);
                }
                sp -= 1;
                let (next_idx, next_t) = stack[sp];
                if next_t <= best_t {
                    curr = next_idx;
                    break;
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn closest_hit_par(
        &self,
        origin: [f64; 3],
        dir: [f64; 3],
        inv_dir: [f64; 3],
        par: [bool; 3],
        neg: [bool; 3],
        t_min: f64,
        t_max: f64,
    ) -> Option<f64> {
        let root = &self.nodes[0];
        aabb_hit_par(root.min, root.max, origin, inv_dir, par, neg, t_min, t_max)?;

        let mut best_t = t_max;
        let mut hit_any = false;
        let mut stack = [(0u32, 0.0_f64); 64];
        let mut sp = 0usize;
        let mut curr = 0u32;

        loop {
            let node = &self.nodes[curr as usize];
            if node.is_leaf {
                let start = node.left_or_first as usize;
                let end = start + node.right_or_count as usize;
                for tri in &self.tris[start..end] {
                    if let Some(t) = intersect_tri(tri, origin, dir, t_min, best_t)
                        && (!hit_any || t < best_t)
                    {
                        best_t = t;
                        hit_any = true;
                    }
                }
            } else {
                let l_idx = node.left_or_first;
                let r_idx = node.right_or_count;
                let l_node = &self.nodes[l_idx as usize];
                let r_node = &self.nodes[r_idx as usize];
                let l_hit = aabb_hit_par(
                    l_node.min, l_node.max, origin, inv_dir, par, neg, t_min, best_t,
                );
                let r_hit = aabb_hit_par(
                    r_node.min, r_node.max, origin, inv_dir, par, neg, t_min, best_t,
                );
                match (l_hit, r_hit) {
                    (Some(lt), Some(rt)) => {
                        if lt <= rt {
                            if sp < stack.len() {
                                stack[sp] = (r_idx, rt);
                                sp += 1;
                            }
                            curr = l_idx;
                            continue;
                        } else {
                            if sp < stack.len() {
                                stack[sp] = (l_idx, lt);
                                sp += 1;
                            }
                            curr = r_idx;
                            continue;
                        }
                    }
                    (Some(_), None) => {
                        curr = l_idx;
                        continue;
                    }
                    (None, Some(_)) => {
                        curr = r_idx;
                        continue;
                    }
                    (None, None) => {}
                }
            }
            loop {
                if sp == 0 {
                    return hit_any.then_some(best_t);
                }
                sp -= 1;
                let (next_idx, next_t) = stack[sp];
                if next_t <= best_t {
                    curr = next_idx;
                    break;
                }
            }
        }
    }
}

#[inline]
fn aabb_hit_fast(
    min: [f64; 3],
    max: [f64; 3],
    origin: [f64; 3],
    inv_dir: [f64; 3],
    neg: [bool; 3],
    t_min: f64,
    t_max: f64,
) -> Option<f64> {
    let mut lo = t_min;
    let mut hi = t_max;

    let (b0_min, b0_max) = if neg[0] {
        (max[0], min[0])
    } else {
        (min[0], max[0])
    };
    let t0_lo = (b0_min - origin[0]) * inv_dir[0];
    let t0_hi = (b0_max - origin[0]) * inv_dir[0];
    if t0_lo > lo {
        lo = t0_lo;
    }
    if t0_hi < hi {
        hi = t0_hi;
    }
    if lo > hi {
        return None;
    }

    let (b1_min, b1_max) = if neg[1] {
        (max[1], min[1])
    } else {
        (min[1], max[1])
    };
    let t1_lo = (b1_min - origin[1]) * inv_dir[1];
    let t1_hi = (b1_max - origin[1]) * inv_dir[1];
    if t1_lo > lo {
        lo = t1_lo;
    }
    if t1_hi < hi {
        hi = t1_hi;
    }
    if lo > hi {
        return None;
    }

    let (b2_min, b2_max) = if neg[2] {
        (max[2], min[2])
    } else {
        (min[2], max[2])
    };
    let t2_lo = (b2_min - origin[2]) * inv_dir[2];
    let t2_hi = (b2_max - origin[2]) * inv_dir[2];
    if t2_lo > lo {
        lo = t2_lo;
    }
    if t2_hi < hi {
        hi = t2_hi;
    }
    (lo <= hi).then_some(lo)
}

#[inline]
#[allow(clippy::too_many_arguments)]
fn aabb_hit_par(
    min: [f64; 3],
    max: [f64; 3],
    origin: [f64; 3],
    inv_dir: [f64; 3],
    par: [bool; 3],
    neg: [bool; 3],
    t_min: f64,
    t_max: f64,
) -> Option<f64> {
    let mut lo = t_min;
    let mut hi = t_max;
    for k in 0..3 {
        if par[k] {
            if origin[k] < min[k] || origin[k] > max[k] {
                return None;
            }
        } else {
            let (b_min, b_max) = if neg[k] {
                (max[k], min[k])
            } else {
                (min[k], max[k])
            };
            lo = lo.max((b_min - origin[k]) * inv_dir[k]);
            hi = hi.min((b_max - origin[k]) * inv_dir[k]);
            if lo > hi {
                return None;
            }
        }
    }
    Some(lo)
}

#[inline]
fn intersect_tri(
    tri: &BvhTri,
    origin: [f64; 3],
    dir: [f64; 3],
    t_min: f64,
    t_max: f64,
) -> Option<f64> {
    let pvec = cross(dir, tri.e2);
    let det = dot(tri.e1, pvec);
    if det.abs() <= 1e-12 {
        return None;
    }
    let inv_det = 1.0 / det;
    let tvec = sub64(origin, tri.p0);
    let u = dot(tvec, pvec) * inv_det;
    if !(-1e-7..=1.0 + 1e-7).contains(&u) {
        return None;
    }
    let qvec = cross(tvec, tri.e1);
    let v = dot(dir, qvec) * inv_det;
    if v < -1e-7 || u + v > 1.0 + 1e-7 {
        return None;
    }
    let t = dot(tri.e2, qvec) * inv_det;
    (t_min..=t_max).contains(&t).then_some(t)
}

fn build_mesh_bvh(triangulation: &Triangulation) -> Bvh {
    let tri_count = triangulation.mesh.triangles.len();
    let mut bvh_tris = Vec::with_capacity(tri_count);
    for (ti, tri) in triangulation.mesh.triangles.iter().enumerate() {
        let p0 = triangulation.mesh.positions[tri[0] as usize].map(f64::from);
        let p1 = triangulation.mesh.positions[tri[1] as usize].map(f64::from);
        let p2 = triangulation.mesh.positions[tri[2] as usize].map(f64::from);
        let e1 = sub64(p1, p0);
        let e2 = sub64(p2, p0);
        let cr = cross(e1, e2);
        if dot(cr, cr) <= 1e-24 {
            continue;
        }
        let min = [
            p0[0].min(p1[0]).min(p2[0]),
            p0[1].min(p1[1]).min(p2[1]),
            p0[2].min(p1[2]).min(p2[2]),
        ];
        let max = [
            p0[0].max(p1[0]).max(p2[0]),
            p0[1].max(p1[1]).max(p2[1]),
            p0[2].max(p1[2]).max(p2[2]),
        ];
        let centroid = [
            (p0[0] + p1[0] + p2[0]) / 3.0,
            (p0[1] + p1[1] + p2[1]) / 3.0,
            (p0[2] + p1[2] + p2[2]) / 3.0,
        ];
        bvh_tris.push(BuildTri {
            p0,
            e1,
            e2,
            min,
            max,
            centroid,
            orig_idx: ti as u32,
        });
    }
    Bvh::build(bvh_tris)
}

fn cosine_hemisphere_samples(count: u32) -> Vec<[f64; 3]> {
    let golden_angle = std::f64::consts::PI * (3.0 - 5.0_f64.sqrt());
    let lz_min_sq = 0.08_f64 * 0.08_f64;
    let mut dirs = Vec::with_capacity(count as usize);
    for i in 0..count {
        let u = (f64::from(i) + 0.5) / f64::from(count);
        let z_sq = lz_min_sq + (1.0 - lz_min_sq) * (1.0 - u);
        let lz = z_sq.sqrt();
        let r = (1.0 - z_sq).max(0.0).sqrt();
        let phi = golden_angle * (f64::from(i) + 0.5);
        let (s, c) = phi.sin_cos();
        dirs.push([r * c, r * s, lz]);
    }
    dirs
}

enum TriVertexLookup {
    Flat { min_id: u64, table: Vec<u32> },
    Map(crate::fast_hash::FastHashMap<VertexId, u32>),
}

impl TriVertexLookup {
    fn from_ids(vertex_ids: &[VertexId]) -> Self {
        let count = vertex_ids.len();
        if count == 0 {
            return Self::Flat {
                min_id: 0,
                table: Vec::new(),
            };
        }
        let mut min_id = u64::MAX;
        let mut max_id = 0u64;
        for &vid in vertex_ids {
            min_id = min_id.min(vid.0);
            max_id = max_id.max(vid.0);
        }
        let span = max_id - min_id;
        let limit = (count.max(64) as u64).saturating_mul(4);
        if span <= limit && (count as u64) < u64::from(u32::MAX) {
            let mut table = vec![u32::MAX; (span as usize) + 1];
            for (i, &vid) in vertex_ids.iter().enumerate() {
                table[(vid.0 - min_id) as usize] = i as u32;
            }
            Self::Flat { min_id, table }
        } else {
            let mut map = crate::fast_hash::map_with_capacity(count);
            for (i, &vid) in vertex_ids.iter().enumerate() {
                map.insert(vid, i as u32);
            }
            Self::Map(map)
        }
    }

    #[inline]
    fn get(&self, id: VertexId) -> Option<u32> {
        match self {
            Self::Flat { min_id, table } => {
                let offset = id.0.checked_sub(*min_id)?;
                let idx = *table.get(offset as usize)?;
                (idx != u32::MAX).then_some(idx)
            }
            Self::Map(map) => map.get(&id).copied(),
        }
    }
}

fn compute_vertex_curvatures(
    mesh: &PolyMesh,
    triangulation: &Triangulation,
) -> Result<Vec<f64>, ModelError> {
    let num_verts = triangulation.mesh.positions.len();
    let mut v_normals = vec![[0.0_f64; 3]; num_verts];
    for tri in &triangulation.mesh.triangles {
        let idx = [tri[0] as usize, tri[1] as usize, tri[2] as usize];
        let p0 = triangulation.mesh.positions[idx[0]].map(f64::from);
        let p1 = triangulation.mesh.positions[idx[1]].map(f64::from);
        let p2 = triangulation.mesh.positions[idx[2]].map(f64::from);
        let n = cross(sub64(p1, p0), sub64(p2, p0));
        for vi in idx {
            v_normals[vi][0] += n[0];
            v_normals[vi][1] += n[1];
            v_normals[vi][2] += n[2];
        }
    }

    let vid_to_idx = TriVertexLookup::from_ids(&triangulation.vertex_ids);
    let mut raw_pairs = Vec::<(u32, u32)>::with_capacity(mesh.edges.len().saturating_mul(2));
    let mut deg_counts = vec![0u32; num_verts];
    for face in mesh.faces.values() {
        face.for_each_boundary_edge(|[va, vb]| {
            if let (Some(ia), Some(ib)) = (vid_to_idx.get(va), vid_to_idx.get(vb))
                && ia != ib
            {
                raw_pairs.push((ia, ib));
                deg_counts[ia as usize] += 1;
                deg_counts[ib as usize] += 1;
            }
        })?;
    }

    let mut offsets = Vec::with_capacity(num_verts + 1);
    let mut total_edges = 0usize;
    for &c in &deg_counts {
        offsets.push(total_edges);
        total_edges += c as usize;
    }
    offsets.push(total_edges);

    let mut write_pos = offsets[..num_verts].to_vec();
    let mut neighbors = vec![0u32; total_edges];
    for &(ia, ib) in &raw_pairs {
        let ua = ia as usize;
        let ub = ib as usize;
        neighbors[write_pos[ua]] = ib;
        write_pos[ua] += 1;
        neighbors[write_pos[ub]] = ia;
        write_pos[ub] += 1;
    }

    let mut curvatures = vec![0.0_f64; num_verts];
    for vi in 0..num_verts {
        let start = offsets[vi];
        let end = offsets[vi + 1];
        if start == end {
            continue;
        }
        let Some(n_v) = normalize64(v_normals[vi]) else {
            continue;
        };
        let slice = &mut neighbors[start..end];
        slice.sort_unstable();
        let mut w = 1usize;
        for r in 1..slice.len() {
            if slice[r] != slice[w - 1] {
                slice[w] = slice[r];
                w += 1;
            }
        }
        let v_pos = triangulation.mesh.positions[vi].map(f64::from);
        let mut offset_sum = [0.0_f64; 3];
        let mut edge_len_sum = 0.0_f64;
        for &ni_u32 in &neighbors[start..start + w] {
            let diff = sub64(
                triangulation.mesh.positions[ni_u32 as usize].map(f64::from),
                v_pos,
            );
            offset_sum[0] += diff[0];
            offset_sum[1] += diff[1];
            offset_sum[2] += diff[2];
            edge_len_sum += dot(diff, diff).sqrt();
        }
        if edge_len_sum > 1e-12 {
            // Convex exposed edges yield positive curvature; concave crevices yield negative.
            curvatures[vi] = (-dot(offset_sum, n_v) / edge_len_sum).clamp(-1.0, 1.0);
        }
    }
    Ok(curvatures)
}

fn mesh_bbox(positions: &[[f32; 3]]) -> ([f64; 3], f64) {
    let mut bbox_min = [f64::INFINITY; 3];
    let mut bbox_max = [f64::NEG_INFINITY; 3];
    for p in positions {
        for k in 0..3 {
            let v = f64::from(p[k]);
            bbox_min[k] = bbox_min[k].min(v);
            bbox_max[k] = bbox_max[k].max(v);
        }
    }
    let center = [
        0.5 * (bbox_min[0] + bbox_max[0]),
        0.5 * (bbox_min[1] + bbox_max[1]),
        0.5 * (bbox_min[2] + bbox_max[2]),
    ];
    let diag_vec = sub64(bbox_max, bbox_min);
    let diag = dot(diag_vec, diag_vec).sqrt();
    (center, diag)
}

#[inline]
fn scale5(pts: [[f64; 3]; 5], s: f64) -> [[f64; 3]; 5] {
    [
        scale64(pts[0], s),
        scale64(pts[1], s),
        scale64(pts[2], s),
        scale64(pts[3], s),
        scale64(pts[4], s),
    ]
}

fn evaluate_preset(
    pos_obj: [f64; 3],
    normal: [f64; 3],
    ao: f64,
    curv: f64,
    ctx: &EvalContext,
) -> PbrSample {
    let p = scale64(pos_obj, ctx.scale);
    let seed = ctx.seed;
    let convex = curv.clamp(0.0, 1.0);
    let concave = (-curv).clamp(0.0, 1.0);
    let occlusion = (1.0 - ao).clamp(0.0, 1.0);

    let base_sample = match ctx.preset {
        MaterialPreset::PaintedMetal => {
            let base = ctx.base_color.unwrap_or([0.20, 0.34, 0.48]);
            let secondary = ctx.secondary_color.unwrap_or([0.76, 0.78, 0.80]);
            let chip_fbm = fbm3::<4>(scale64(p, 1.4), seed);
            let (vf1, vedge) = voronoi3(scale64(p, 2.2), seed ^ 0x1111_2222);
            let micro = fbm3::<3>(scale64(p, 6.5), seed ^ 0x3333_4444);

            let flake_edge = 1.0 - smoothstep(0.0, 0.28, vedge);
            let wear_signal = convex * 0.85 + (chip_fbm - 0.35) * 0.55 + flake_edge * 0.25;
            let wear_mask = (smoothstep(0.42, 0.72, wear_signal) * ctx.wear_amount).clamp(0.0, 1.0);

            let cavity = occlusion + concave * 0.45;
            let grime =
                (smoothstep(0.10, 0.65, cavity) * (0.65 + 0.35 * chip_fbm) * ctx.grime_amount)
                    .clamp(0.0, 1.0);

            let paint_col = scale_rgb(base, 0.92 + 0.16 * micro);
            let metal_col = scale_rgb(secondary, 0.94 + 0.12 * vf1.min(1.0));
            let albedo = lerp_rgb(
                lerp_rgb(paint_col, metal_col, wear_mask),
                [0.08, 0.07, 0.06],
                grime * 0.75,
            );
            let metallic = (lerp(0.15, 0.92, wear_mask) * (1.0 - grime * 0.65)).clamp(0.0, 1.0);
            let roughness = (lerp(0.38, 0.22, wear_mask)
                + (micro - 0.5) * 0.06
                + grime * 0.42
                + ctx.roughness_bias)
                .clamp(0.04, 1.0);
            let height = (1.0 - wear_mask) * 0.35 + (micro - 0.5) * 0.08 * (1.0 - wear_mask * 0.5)
                - grime * 0.04;
            PbrSample {
                albedo,
                roughness,
                metallic,
                height,
            }
        }
        MaterialPreset::BrushedMetal => {
            let base = ctx.base_color.unwrap_or([0.72, 0.75, 0.78]);
            let secondary = ctx.secondary_color.unwrap_or([0.52, 0.56, 0.60]);
            let p_brush = [p[0] * 0.35, p[1] * 6.0, p[2] * 6.0];
            let streaks = fbm3::<4>(p_brush, seed);
            let fine = fbm3::<2>([p[0] * 0.70, p[1] * 14.0, p[2] * 14.0], seed ^ 0x5555_6666);

            let edge_polish = (smoothstep(0.25, 0.75, convex) * ctx.wear_amount).clamp(0.0, 1.0);
            let cavity = occlusion + concave * 0.40;
            let grime = (smoothstep(0.12, 0.70, cavity) * ctx.grime_amount).clamp(0.0, 1.0);

            let mut albedo = lerp_rgb(secondary, base, (0.35 + 0.65 * streaks).clamp(0.0, 1.0));
            albedo = lerp_rgb(albedo, [0.90, 0.92, 0.95], edge_polish * 0.25);
            albedo = lerp_rgb(albedo, [0.12, 0.12, 0.11], grime * 0.65);

            let metallic = (lerp(0.90, 0.96, streaks) - grime * 0.12).clamp(0.0, 1.0);
            let roughness = (lerp(0.20, 0.38, 1.0 - streaks) + (fine - 0.5) * 0.06
                - edge_polish * 0.06
                + grime * 0.35
                + ctx.roughness_bias)
                .clamp(0.04, 1.0);
            let height = streaks * 0.18 + fine * 0.08;
            PbrSample {
                albedo,
                roughness,
                metallic,
                height,
            }
        }
        MaterialPreset::WeatheredStone => {
            let base = ctx.base_color.unwrap_or([0.48, 0.46, 0.42]);
            let secondary = ctx.secondary_color.unwrap_or([0.26, 0.36, 0.22]);
            let macro_n = fbm3::<4>(scale64(p, 0.85), seed);
            let detail_n = fbm3::<3>(scale64(p, 3.2), seed ^ 0x7777_8888);
            let (vf1, vedge) = voronoi3(scale64(p, 1.6), seed ^ 0x2222_9999);

            let crack_mask = 1.0 - smoothstep(0.02, 0.14, vedge);
            let edge_wear = (smoothstep(0.20, 0.70, convex) * ctx.wear_amount).clamp(0.0, 1.0);
            let cavity = occlusion * 0.80 + concave * 0.50 + crack_mask * 0.35;
            let moss_mask = (smoothstep(0.18, 0.68, cavity + (macro_n - 0.45) * 0.45)
                * ctx.grime_amount)
                .clamp(0.0, 1.0);

            let mut stone_col = scale_rgb(base, 0.78 + 0.32 * macro_n + 0.14 * detail_n);
            stone_col = lerp_rgb(stone_col, scale_rgb(base, 1.32), edge_wear * 0.55);
            stone_col = scale_rgb(stone_col, 1.0 - crack_mask * 0.45);
            let albedo = lerp_rgb(
                stone_col,
                scale_rgb(secondary, 0.85 + 0.30 * detail_n),
                moss_mask * 0.82,
            );

            let metallic = 0.0;
            let roughness = (lerp(
                0.78,
                0.96,
                (0.50 * detail_n + 0.30 * crack_mask + 0.20 * moss_mask).clamp(0.0, 1.0),
            ) - edge_wear * 0.05
                + ctx.roughness_bias)
                .clamp(0.04, 1.0);
            let height =
                macro_n * 0.45 + detail_n * 0.22 + (1.0 - vf1.min(1.0)) * 0.12 - crack_mask * 0.35;
            PbrSample {
                albedo,
                roughness,
                metallic,
                height,
            }
        }
        MaterialPreset::WoodGrain => {
            let base = ctx.base_color.unwrap_or([0.52, 0.34, 0.18]);
            let secondary = ctx.secondary_color.unwrap_or([0.28, 0.16, 0.08]);
            let warp = (fbm3::<3>(scale64(p, 1.1), seed) - 0.5) * 0.85;
            let radial = p[0].hypot(p[1]) + warp;
            let ring_wave = (radial * 18.0).sin() * 0.5 + 0.5;
            let rings = smoothstep(0.15, 0.88, ring_wave);
            let fiber = fbm3::<3>([p[0] * 8.0, p[1] * 8.0, p[2] * 0.65], seed ^ 0x4444_AAAA);

            let edge_wear = (smoothstep(0.25, 0.75, convex) * ctx.wear_amount).clamp(0.0, 1.0);
            let cavity = occlusion + concave * 0.40;
            let grime = (smoothstep(0.15, 0.70, cavity) * ctx.grime_amount).clamp(0.0, 1.0);

            let mut wood = lerp_rgb(
                secondary,
                base,
                (rings * 0.72 + fiber * 0.28).clamp(0.0, 1.0),
            );
            wood = lerp_rgb(wood, scale_rgb(base, 1.20), edge_wear * 0.30);
            let albedo = lerp_rgb(wood, [0.10, 0.07, 0.05], grime * 0.65);

            let metallic = 0.0;
            let roughness = (lerp(
                0.52,
                0.78,
                (1.0 - rings * 0.55 + (fiber - 0.5) * 0.30).clamp(0.0, 1.0),
            ) - edge_wear * 0.08
                + grime * 0.20
                + ctx.roughness_bias)
                .clamp(0.04, 1.0);
            let height = rings * 0.22 + fiber * 0.14;
            PbrSample {
                albedo,
                roughness,
                metallic,
                height,
            }
        }
        MaterialPreset::Concrete => {
            let base = ctx.base_color.unwrap_or([0.58, 0.57, 0.54]);
            let secondary = ctx.secondary_color.unwrap_or([0.38, 0.37, 0.35]);
            let blotch = fbm3::<4>(scale64(p, 0.75), seed);
            let speckle = fbm3::<3>(scale64(p, 11.0), seed ^ 0x9999_1111);
            let (vf1, _vedge) = voronoi3(scale64(p, 4.5), seed ^ 0xBBBB_3333);

            let pore = 1.0 - smoothstep(0.0, 0.22, vf1);
            let edge_wear = (smoothstep(0.25, 0.75, convex) * ctx.wear_amount).clamp(0.0, 1.0);
            let cavity = occlusion + concave * 0.45;
            let grime = (smoothstep(0.12, 0.68, cavity + (1.0 - blotch) * 0.25) * ctx.grime_amount)
                .clamp(0.0, 1.0);

            let mut col = lerp_rgb(
                secondary,
                base,
                (0.30 + 0.55 * blotch + 0.25 * (speckle - 0.5)).clamp(0.0, 1.0),
            );
            col = lerp_rgb(col, scale_rgb(base, 1.18), edge_wear * 0.40);
            col = scale_rgb(col, 1.0 - pore * 0.35);
            let albedo = lerp_rgb(col, [0.16, 0.16, 0.15], grime * 0.55);

            let metallic = 0.0;
            let roughness = (lerp(
                0.80,
                0.98,
                (0.45 * speckle + 0.35 * pore + 0.20 * grime).clamp(0.0, 1.0),
            ) + ctx.roughness_bias)
                .clamp(0.04, 1.0);
            let height = blotch * 0.18 + speckle * 0.14 - pore * 0.32;
            PbrSample {
                albedo,
                roughness,
                metallic,
                height,
            }
        }
        MaterialPreset::ScifiPanel => {
            let base = ctx.base_color.unwrap_or([0.24, 0.28, 0.33]);
            let secondary = ctx.secondary_color.unwrap_or([0.70, 0.74, 0.78]);
            let gp = [p[0] * 1.25 + 0.37, p[1] * 1.25 + 0.37, p[2] * 1.25 + 0.37];
            let mut seam = 0.0_f64;
            let mut bevel = 0.0_f64;
            for k in 0..3 {
                let axis_vis = 1.0 - smoothstep(0.68, 0.94, normal[k].abs());
                let f = gp[k].rem_euclid(1.0);
                let d = f.min(1.0 - f);
                let s = (1.0 - smoothstep(0.018, 0.042, d)) * axis_vis;
                let b = (1.0 - smoothstep(0.042, 0.085, d)) * axis_vis;
                seam = seam.max(s);
                bevel = bevel.max(b);
            }
            let panel_val = hash3_f64(
                gp[0].floor() as i32,
                gp[1].floor() as i32,
                gp[2].floor() as i32,
                seed ^ 0xC0DE_1234,
            );
            let micro = fbm3::<3>(scale64(p, 5.0), seed);

            let edge_signal =
                convex * 0.90 + (bevel - seam).max(0.0) * 0.35 + (micro - 0.40) * 0.35;
            let wear_mask = (smoothstep(0.32, 0.68, edge_signal) * ctx.wear_amount).clamp(0.0, 1.0);
            let cavity = occlusion + concave * 0.40 + seam * 0.70;
            let grime = (smoothstep(0.12, 0.72, cavity) * ctx.grime_amount).clamp(0.0, 1.0);

            let panel_col = scale_rgb(base, 0.92 + 0.16 * panel_val + 0.08 * (micro - 0.5));
            let mut col = lerp_rgb(panel_col, secondary, wear_mask);
            col = scale_rgb(col, 1.0 - seam * 0.62);
            let albedo = lerp_rgb(col, [0.06, 0.07, 0.08], grime * 0.60);

            let metallic = (lerp(
                0.72,
                0.92,
                (wear_mask * 0.65 + (1.0 - seam) * 0.35).clamp(0.0, 1.0),
            ) * (1.0 - grime * 0.25))
                .clamp(0.0, 1.0);
            let roughness = (lerp(
                0.26,
                0.52,
                ((1.0 - wear_mask) * 0.55 + seam * 0.35 + (micro - 0.5) * 0.15).clamp(0.0, 1.0),
            ) + grime * 0.22
                + ctx.roughness_bias)
                .clamp(0.04, 1.0);
            let height = (1.0 - bevel * 0.25 - seam * 0.55) * 0.50 + (micro - 0.5) * 0.05;
            PbrSample {
                albedo,
                roughness,
                metallic,
                height,
            }
        }
    };

    if ctx.top_coat.is_none() || ctx.top_coat_amount <= 0.0 {
        return base_sample;
    }

    apply_top_coat(base_sample, p, normal, ao, curv, ctx)
}

/// Evaluate the center PBR sample plus the 4 finite-difference neighbor heights in one batched
/// pass, sharing noise lattice hashes and Voronoi cells across the 5 nearby sample points while
/// skipping non-height shading channels for the 4 neighbors.
fn evaluate_preset_with_fd_heights(
    pos_objs: [[f64; 3]; 5],
    normal: [f64; 3],
    ao: f64,
    curv: f64,
    ctx: &EvalContext,
) -> (PbrSample, [f64; 4]) {
    let p = scale5(pos_objs, ctx.scale);
    let seed = ctx.seed;
    let convex = curv.clamp(0.0, 1.0);
    let concave = (-curv).clamp(0.0, 1.0);
    let occlusion = (1.0 - ao).clamp(0.0, 1.0);

    let (base_sample, fd_heights) = match ctx.preset {
        MaterialPreset::PaintedMetal => {
            let base = ctx.base_color.unwrap_or([0.20, 0.34, 0.48]);
            let secondary = ctx.secondary_color.unwrap_or([0.76, 0.78, 0.80]);
            let chip_fbm = fbm3_5::<4>(&scale5(p, 1.4), seed);
            let vor = voronoi3_5(&scale5(p, 2.2), seed ^ 0x1111_2222, true);
            let micro = fbm3_5::<3>(&scale5(p, 6.5), seed ^ 0x3333_4444);

            let cavity = occlusion + concave * 0.45;
            let cavity_s = smoothstep(0.10, 0.65, cavity);

            let flake_edge0 = 1.0 - smoothstep(0.0, 0.28, vor[0].1);
            let wear_signal0 = convex * 0.85 + (chip_fbm[0] - 0.35) * 0.55 + flake_edge0 * 0.25;
            let wear_mask0 =
                (smoothstep(0.42, 0.72, wear_signal0) * ctx.wear_amount).clamp(0.0, 1.0);
            let grime0 =
                (cavity_s * (0.65 + 0.35 * chip_fbm[0]) * ctx.grime_amount).clamp(0.0, 1.0);

            let paint_col = scale_rgb(base, 0.92 + 0.16 * micro[0]);
            let metal_col = scale_rgb(secondary, 0.94 + 0.12 * vor[0].0.min(1.0));
            let albedo = lerp_rgb(
                lerp_rgb(paint_col, metal_col, wear_mask0),
                [0.08, 0.07, 0.06],
                grime0 * 0.75,
            );
            let metallic = (lerp(0.15, 0.92, wear_mask0) * (1.0 - grime0 * 0.65)).clamp(0.0, 1.0);
            let roughness = (lerp(0.38, 0.22, wear_mask0)
                + (micro[0] - 0.5) * 0.06
                + grime0 * 0.42
                + ctx.roughness_bias)
                .clamp(0.04, 1.0);
            let height0 = (1.0 - wear_mask0) * 0.35
                + (micro[0] - 0.5) * 0.08 * (1.0 - wear_mask0 * 0.5)
                - grime0 * 0.04;

            let heights = std::array::from_fn(|k| {
                let i = k + 1;
                let flake_edge = 1.0 - smoothstep(0.0, 0.28, vor[i].1);
                let wear_signal = convex * 0.85 + (chip_fbm[i] - 0.35) * 0.55 + flake_edge * 0.25;
                let wear_mask =
                    (smoothstep(0.42, 0.72, wear_signal) * ctx.wear_amount).clamp(0.0, 1.0);
                let grime =
                    (cavity_s * (0.65 + 0.35 * chip_fbm[i]) * ctx.grime_amount).clamp(0.0, 1.0);
                (1.0 - wear_mask) * 0.35 + (micro[i] - 0.5) * 0.08 * (1.0 - wear_mask * 0.5)
                    - grime * 0.04
            });
            (
                PbrSample {
                    albedo,
                    roughness,
                    metallic,
                    height: height0,
                },
                heights,
            )
        }
        MaterialPreset::BrushedMetal => {
            let base = ctx.base_color.unwrap_or([0.72, 0.75, 0.78]);
            let secondary = ctx.secondary_color.unwrap_or([0.52, 0.56, 0.60]);
            let p_brush = std::array::from_fn(|i| [p[i][0] * 0.35, p[i][1] * 6.0, p[i][2] * 6.0]);
            let streaks = fbm3_5::<4>(&p_brush, seed);
            let p_fine = std::array::from_fn(|i| [p[i][0] * 0.70, p[i][1] * 14.0, p[i][2] * 14.0]);
            let fine = fbm3_5::<2>(&p_fine, seed ^ 0x5555_6666);

            let edge_polish = (smoothstep(0.25, 0.75, convex) * ctx.wear_amount).clamp(0.0, 1.0);
            let cavity = occlusion + concave * 0.40;
            let grime = (smoothstep(0.12, 0.70, cavity) * ctx.grime_amount).clamp(0.0, 1.0);

            let mut albedo = lerp_rgb(secondary, base, (0.35 + 0.65 * streaks[0]).clamp(0.0, 1.0));
            albedo = lerp_rgb(albedo, [0.90, 0.92, 0.95], edge_polish * 0.25);
            albedo = lerp_rgb(albedo, [0.12, 0.12, 0.11], grime * 0.65);

            let metallic = (lerp(0.90, 0.96, streaks[0]) - grime * 0.12).clamp(0.0, 1.0);
            let roughness = (lerp(0.20, 0.38, 1.0 - streaks[0]) + (fine[0] - 0.5) * 0.06
                - edge_polish * 0.06
                + grime * 0.35
                + ctx.roughness_bias)
                .clamp(0.04, 1.0);
            let height0 = streaks[0] * 0.18 + fine[0] * 0.08;
            let heights = std::array::from_fn(|i| streaks[i + 1] * 0.18 + fine[i + 1] * 0.08);
            (
                PbrSample {
                    albedo,
                    roughness,
                    metallic,
                    height: height0,
                },
                heights,
            )
        }
        MaterialPreset::WeatheredStone => {
            let base = ctx.base_color.unwrap_or([0.48, 0.46, 0.42]);
            let secondary = ctx.secondary_color.unwrap_or([0.26, 0.36, 0.22]);
            let macro_n = fbm3_5::<4>(&scale5(p, 0.85), seed);
            let detail_n = fbm3_5::<3>(&scale5(p, 3.2), seed ^ 0x7777_8888);
            let vor = voronoi3_5(&scale5(p, 1.6), seed ^ 0x2222_9999, true);

            let crack_mask0 = 1.0 - smoothstep(0.02, 0.14, vor[0].1);
            let edge_wear = (smoothstep(0.20, 0.70, convex) * ctx.wear_amount).clamp(0.0, 1.0);
            let cavity = occlusion * 0.80 + concave * 0.50 + crack_mask0 * 0.35;
            let moss_mask = (smoothstep(0.18, 0.68, cavity + (macro_n[0] - 0.45) * 0.45)
                * ctx.grime_amount)
                .clamp(0.0, 1.0);

            let mut stone_col = scale_rgb(base, 0.78 + 0.32 * macro_n[0] + 0.14 * detail_n[0]);
            stone_col = lerp_rgb(stone_col, scale_rgb(base, 1.32), edge_wear * 0.55);
            stone_col = scale_rgb(stone_col, 1.0 - crack_mask0 * 0.45);
            let albedo = lerp_rgb(
                stone_col,
                scale_rgb(secondary, 0.85 + 0.30 * detail_n[0]),
                moss_mask * 0.82,
            );

            let metallic = 0.0;
            let roughness = (lerp(
                0.78,
                0.96,
                (0.50 * detail_n[0] + 0.30 * crack_mask0 + 0.20 * moss_mask).clamp(0.0, 1.0),
            ) - edge_wear * 0.05
                + ctx.roughness_bias)
                .clamp(0.04, 1.0);
            let height0 = macro_n[0] * 0.45 + detail_n[0] * 0.22 + (1.0 - vor[0].0.min(1.0)) * 0.12
                - crack_mask0 * 0.35;

            let heights = std::array::from_fn(|k| {
                let i = k + 1;
                let crack_mask = 1.0 - smoothstep(0.02, 0.14, vor[i].1);
                macro_n[i] * 0.45 + detail_n[i] * 0.22 + (1.0 - vor[i].0.min(1.0)) * 0.12
                    - crack_mask * 0.35
            });
            (
                PbrSample {
                    albedo,
                    roughness,
                    metallic,
                    height: height0,
                },
                heights,
            )
        }
        MaterialPreset::WoodGrain => {
            let base = ctx.base_color.unwrap_or([0.52, 0.34, 0.18]);
            let secondary = ctx.secondary_color.unwrap_or([0.28, 0.16, 0.08]);
            let warp_fbm = fbm3_5::<3>(&scale5(p, 1.1), seed);
            let p_fiber = std::array::from_fn(|i| [p[i][0] * 8.0, p[i][1] * 8.0, p[i][2] * 0.65]);
            let fiber = fbm3_5::<3>(&p_fiber, seed ^ 0x4444_AAAA);

            let warp0 = (warp_fbm[0] - 0.5) * 0.85;
            let radial0 = p[0][0].hypot(p[0][1]) + warp0;
            let ring_wave0 = (radial0 * 18.0).sin() * 0.5 + 0.5;
            let rings0 = smoothstep(0.15, 0.88, ring_wave0);

            let edge_wear = (smoothstep(0.25, 0.75, convex) * ctx.wear_amount).clamp(0.0, 1.0);
            let cavity = occlusion + concave * 0.40;
            let grime = (smoothstep(0.15, 0.70, cavity) * ctx.grime_amount).clamp(0.0, 1.0);

            let mut wood = lerp_rgb(
                secondary,
                base,
                (rings0 * 0.72 + fiber[0] * 0.28).clamp(0.0, 1.0),
            );
            wood = lerp_rgb(wood, scale_rgb(base, 1.20), edge_wear * 0.30);
            let albedo = lerp_rgb(wood, [0.10, 0.07, 0.05], grime * 0.65);

            let metallic = 0.0;
            let roughness = (lerp(
                0.52,
                0.78,
                (1.0 - rings0 * 0.55 + (fiber[0] - 0.5) * 0.30).clamp(0.0, 1.0),
            ) - edge_wear * 0.08
                + grime * 0.20
                + ctx.roughness_bias)
                .clamp(0.04, 1.0);
            let height0 = rings0 * 0.22 + fiber[0] * 0.14;

            let heights = std::array::from_fn(|k| {
                let i = k + 1;
                let warp = (warp_fbm[i] - 0.5) * 0.85;
                let radial = p[i][0].hypot(p[i][1]) + warp;
                let ring_wave = (radial * 18.0).sin() * 0.5 + 0.5;
                let rings = smoothstep(0.15, 0.88, ring_wave);
                rings * 0.22 + fiber[i] * 0.14
            });
            (
                PbrSample {
                    albedo,
                    roughness,
                    metallic,
                    height: height0,
                },
                heights,
            )
        }
        MaterialPreset::Concrete => {
            let base = ctx.base_color.unwrap_or([0.58, 0.57, 0.54]);
            let secondary = ctx.secondary_color.unwrap_or([0.38, 0.37, 0.35]);
            let blotch = fbm3_5::<4>(&scale5(p, 0.75), seed);
            let speckle = fbm3_5::<3>(&scale5(p, 11.0), seed ^ 0x9999_1111);
            let vor = voronoi3_5(&scale5(p, 4.5), seed ^ 0xBBBB_3333, false);

            let pore0 = 1.0 - smoothstep(0.0, 0.22, vor[0].0);
            let edge_wear = (smoothstep(0.25, 0.75, convex) * ctx.wear_amount).clamp(0.0, 1.0);
            let cavity = occlusion + concave * 0.45;
            let grime = (smoothstep(0.12, 0.68, cavity + (1.0 - blotch[0]) * 0.25)
                * ctx.grime_amount)
                .clamp(0.0, 1.0);

            let mut col = lerp_rgb(
                secondary,
                base,
                (0.30 + 0.55 * blotch[0] + 0.25 * (speckle[0] - 0.5)).clamp(0.0, 1.0),
            );
            col = lerp_rgb(col, scale_rgb(base, 1.18), edge_wear * 0.40);
            col = scale_rgb(col, 1.0 - pore0 * 0.35);
            let albedo = lerp_rgb(col, [0.16, 0.16, 0.15], grime * 0.55);

            let metallic = 0.0;
            let roughness = (lerp(
                0.80,
                0.98,
                (0.45 * speckle[0] + 0.35 * pore0 + 0.20 * grime).clamp(0.0, 1.0),
            ) + ctx.roughness_bias)
                .clamp(0.04, 1.0);
            let height0 = blotch[0] * 0.18 + speckle[0] * 0.14 - pore0 * 0.32;

            let heights = std::array::from_fn(|k| {
                let i = k + 1;
                let pore = 1.0 - smoothstep(0.0, 0.22, vor[i].0);
                blotch[i] * 0.18 + speckle[i] * 0.14 - pore * 0.32
            });
            (
                PbrSample {
                    albedo,
                    roughness,
                    metallic,
                    height: height0,
                },
                heights,
            )
        }
        MaterialPreset::ScifiPanel => {
            let base = ctx.base_color.unwrap_or([0.24, 0.28, 0.33]);
            let secondary = ctx.secondary_color.unwrap_or([0.70, 0.74, 0.78]);
            let axis_vis = [
                1.0 - smoothstep(0.68, 0.94, normal[0].abs()),
                1.0 - smoothstep(0.68, 0.94, normal[1].abs()),
                1.0 - smoothstep(0.68, 0.94, normal[2].abs()),
            ];
            let micro = fbm3_5::<3>(&scale5(p, 5.0), seed);

            let gp0 = [
                p[0][0] * 1.25 + 0.37,
                p[0][1] * 1.25 + 0.37,
                p[0][2] * 1.25 + 0.37,
            ];
            let mut seam0 = 0.0_f64;
            let mut bevel0 = 0.0_f64;
            for k in 0..3 {
                let f = gp0[k].rem_euclid(1.0);
                let d = f.min(1.0 - f);
                let s = (1.0 - smoothstep(0.018, 0.042, d)) * axis_vis[k];
                let b = (1.0 - smoothstep(0.042, 0.085, d)) * axis_vis[k];
                seam0 = seam0.max(s);
                bevel0 = bevel0.max(b);
            }
            let panel_val = hash3_f64(
                gp0[0].floor() as i32,
                gp0[1].floor() as i32,
                gp0[2].floor() as i32,
                seed ^ 0xC0DE_1234,
            );

            let edge_signal =
                convex * 0.90 + (bevel0 - seam0).max(0.0) * 0.35 + (micro[0] - 0.40) * 0.35;
            let wear_mask = (smoothstep(0.32, 0.68, edge_signal) * ctx.wear_amount).clamp(0.0, 1.0);
            let cavity = occlusion + concave * 0.40 + seam0 * 0.70;
            let grime = (smoothstep(0.12, 0.72, cavity) * ctx.grime_amount).clamp(0.0, 1.0);

            let panel_col = scale_rgb(base, 0.92 + 0.16 * panel_val + 0.08 * (micro[0] - 0.5));
            let mut col = lerp_rgb(panel_col, secondary, wear_mask);
            col = scale_rgb(col, 1.0 - seam0 * 0.62);
            let albedo = lerp_rgb(col, [0.06, 0.07, 0.08], grime * 0.60);

            let metallic = (lerp(
                0.72,
                0.92,
                (wear_mask * 0.65 + (1.0 - seam0) * 0.35).clamp(0.0, 1.0),
            ) * (1.0 - grime * 0.25))
                .clamp(0.0, 1.0);
            let roughness = (lerp(
                0.26,
                0.52,
                ((1.0 - wear_mask) * 0.55 + seam0 * 0.35 + (micro[0] - 0.5) * 0.15).clamp(0.0, 1.0),
            ) + grime * 0.22
                + ctx.roughness_bias)
                .clamp(0.04, 1.0);
            let height0 = (1.0 - bevel0 * 0.25 - seam0 * 0.55) * 0.50 + (micro[0] - 0.5) * 0.05;

            let heights = std::array::from_fn(|idx| {
                let i = idx + 1;
                let gp = [
                    p[i][0] * 1.25 + 0.37,
                    p[i][1] * 1.25 + 0.37,
                    p[i][2] * 1.25 + 0.37,
                ];
                let mut seam = 0.0_f64;
                let mut bevel = 0.0_f64;
                for k in 0..3 {
                    let f = gp[k].rem_euclid(1.0);
                    let d = f.min(1.0 - f);
                    let s = (1.0 - smoothstep(0.018, 0.042, d)) * axis_vis[k];
                    let b = (1.0 - smoothstep(0.042, 0.085, d)) * axis_vis[k];
                    seam = seam.max(s);
                    bevel = bevel.max(b);
                }
                (1.0 - bevel * 0.25 - seam * 0.55) * 0.50 + (micro[i] - 0.5) * 0.05
            });
            (
                PbrSample {
                    albedo,
                    roughness,
                    metallic,
                    height: height0,
                },
                heights,
            )
        }
    };

    if ctx.top_coat.is_none() || ctx.top_coat_amount <= 0.0 {
        return (base_sample, fd_heights);
    }

    apply_top_coat_5(base_sample, fd_heights, p, normal, ao, curv, ctx)
}

fn apply_top_coat(
    base: PbrSample,
    p: [f64; 3],
    n: [f64; 3],
    ao: f64,
    curv: f64,
    ctx: &EvalContext,
) -> PbrSample {
    let Some(coat) = ctx.top_coat else {
        return base;
    };
    let amount = ctx.top_coat_amount;
    if amount <= 0.0 {
        return base;
    }
    let threshold = ctx.top_coat_threshold;
    let seed = ctx.seed;

    let (mask, coat_albedo, coat_roughness, coat_metallic, height_delta) = match coat {
        TopCoatKind::Snow => {
            if n[2] + 0.125 < threshold - 0.12 - 1e-9 {
                return base;
            }
            let fbm = fbm3::<4>(scale64(p, 1.35), seed.wrapping_add(37));
            let mask = (smoothstep(
                threshold - 0.12,
                threshold + 0.18,
                n[2] + (fbm - 0.5) * 0.25,
            ) * amount)
                .clamp(0.0, 1.0);
            if mask == 0.0 {
                return base;
            }
            let micro = fbm3::<3>(scale64(p, 6.0), seed.wrapping_add(53));
            (
                mask,
                [0.92, 0.95, 0.98],
                0.66 + 0.12 * micro,
                0.0,
                (0.18 + 0.08 * (micro - 0.5)) * mask,
            )
        }
        TopCoatKind::Moss => {
            let n_ao = n[2] + (1.0 - ao) * 0.35;
            if n_ao + 0.175 < threshold - 0.18 - 1e-9 {
                return base;
            }
            let fbm = fbm3::<4>(scale64(p, 1.35), seed.wrapping_add(37));
            let mask = (smoothstep(
                threshold - 0.18,
                threshold + 0.22,
                n_ao + (fbm - 0.5) * 0.35,
            ) * amount)
                .clamp(0.0, 1.0);
            if mask == 0.0 {
                return base;
            }
            let micro = fbm3::<3>(scale64(p, 6.0), seed.wrapping_add(53));
            (
                mask,
                [
                    (0.15 + 0.10 * fbm).clamp(0.0, 1.0),
                    (0.33 + 0.10 * micro).clamp(0.0, 1.0),
                    0.12,
                ],
                0.86 + 0.08 * micro,
                0.0,
                (0.10 + 0.06 * (micro - 0.5)) * mask,
            )
        }
        TopCoatKind::Dust => {
            let n_ao = n[2] * 0.8 + (1.0 - ao) * 0.35;
            if n_ao + 0.1 < threshold - 0.2 - 1e-9 {
                return base;
            }
            let fbm = fbm3::<4>(scale64(p, 1.35), seed.wrapping_add(37));
            let mask = (smoothstep(threshold - 0.2, threshold + 0.25, n_ao + (fbm - 0.5) * 0.2)
                * amount)
                .clamp(0.0, 1.0);
            if mask == 0.0 {
                return base;
            }
            (
                mask,
                [0.66, 0.61, 0.53],
                0.90,
                0.0,
                (0.04 + 0.03 * (fbm - 0.5)) * mask,
            )
        }
        TopCoatKind::RustStreaks => {
            let side_upper_bias = 1.0 - (-n[2]).max(0.0) * 0.5;
            let curv_term = curv.max(0.0) * 0.45;
            let ao_term = (1.0 - ao) * 0.45;
            if ((1.0 + curv_term) + ao_term) * side_upper_bias < threshold - 0.15 - 1e-9 {
                return base;
            }
            let fbm = fbm3::<4>([p[0] * 3.5, p[1] * 3.5, p[2] * 0.55], seed.wrapping_add(71));
            let signal = (fbm + curv_term + ao_term) * side_upper_bias;
            let mask =
                (smoothstep(threshold - 0.15, threshold + 0.25, signal) * amount).clamp(0.0, 1.0);
            if mask == 0.0 {
                return base;
            }
            (
                mask,
                [
                    (0.42 + 0.14 * fbm).clamp(0.0, 1.0),
                    (0.17 + 0.09 * fbm).clamp(0.0, 1.0),
                    0.07,
                ],
                0.84,
                0.08,
                -0.05 * mask,
            )
        }
    };

    PbrSample {
        albedo: lerp_rgb(base.albedo, coat_albedo, mask),
        roughness: lerp(base.roughness, coat_roughness, mask).clamp(0.04, 1.0),
        metallic: lerp(base.metallic, coat_metallic, mask).clamp(0.0, 1.0),
        height: base.height + height_delta,
    }
}

fn apply_top_coat_5(
    base: PbrSample,
    mut fd_heights: [f64; 4],
    p: [[f64; 3]; 5],
    n: [f64; 3],
    ao: f64,
    curv: f64,
    ctx: &EvalContext,
) -> (PbrSample, [f64; 4]) {
    let Some(coat) = ctx.top_coat else {
        return (base, fd_heights);
    };
    let amount = ctx.top_coat_amount;
    if amount <= 0.0 {
        return (base, fd_heights);
    }
    let threshold = ctx.top_coat_threshold;
    let seed = ctx.seed;

    let (mask0, coat_albedo, coat_roughness, coat_metallic, height_delta0) = match coat {
        TopCoatKind::Snow => {
            if n[2] + 0.125 < threshold - 0.12 - 1e-9 {
                return (base, fd_heights);
            }
            let fbm = fbm3_5::<4>(&scale5(p, 1.35), seed.wrapping_add(37));
            let masks = std::array::from_fn::<f64, 5, _>(|i| {
                (smoothstep(
                    threshold - 0.12,
                    threshold + 0.18,
                    n[2] + (fbm[i] - 0.5) * 0.25,
                ) * amount)
                    .clamp(0.0, 1.0)
            });
            if masks.iter().all(|&m| m == 0.0) {
                return (base, fd_heights);
            }
            let micro = fbm3_5::<3>(&scale5(p, 6.0), seed.wrapping_add(53));
            for (h, (&m, &mi)) in fd_heights
                .iter_mut()
                .zip(masks[1..].iter().zip(&micro[1..]))
            {
                if m > 0.0 {
                    *h += (0.18 + 0.08 * (mi - 0.5)) * m;
                }
            }
            if masks[0] == 0.0 {
                return (base, fd_heights);
            }
            (
                masks[0],
                [0.92, 0.95, 0.98],
                0.66 + 0.12 * micro[0],
                0.0,
                (0.18 + 0.08 * (micro[0] - 0.5)) * masks[0],
            )
        }
        TopCoatKind::Moss => {
            let n_ao = n[2] + (1.0 - ao) * 0.35;
            if n_ao + 0.175 < threshold - 0.18 - 1e-9 {
                return (base, fd_heights);
            }
            let fbm = fbm3_5::<4>(&scale5(p, 1.35), seed.wrapping_add(37));
            let masks = std::array::from_fn::<f64, 5, _>(|i| {
                (smoothstep(
                    threshold - 0.18,
                    threshold + 0.22,
                    n_ao + (fbm[i] - 0.5) * 0.35,
                ) * amount)
                    .clamp(0.0, 1.0)
            });
            if masks.iter().all(|&m| m == 0.0) {
                return (base, fd_heights);
            }
            let micro = fbm3_5::<3>(&scale5(p, 6.0), seed.wrapping_add(53));
            for (h, (&m, &mi)) in fd_heights
                .iter_mut()
                .zip(masks[1..].iter().zip(&micro[1..]))
            {
                if m > 0.0 {
                    *h += (0.10 + 0.06 * (mi - 0.5)) * m;
                }
            }
            if masks[0] == 0.0 {
                return (base, fd_heights);
            }
            (
                masks[0],
                [
                    (0.15 + 0.10 * fbm[0]).clamp(0.0, 1.0),
                    (0.33 + 0.10 * micro[0]).clamp(0.0, 1.0),
                    0.12,
                ],
                0.86 + 0.08 * micro[0],
                0.0,
                (0.10 + 0.06 * (micro[0] - 0.5)) * masks[0],
            )
        }
        TopCoatKind::Dust => {
            let n_ao = n[2] * 0.8 + (1.0 - ao) * 0.35;
            if n_ao + 0.1 < threshold - 0.2 - 1e-9 {
                return (base, fd_heights);
            }
            let fbm = fbm3_5::<4>(&scale5(p, 1.35), seed.wrapping_add(37));
            let masks = std::array::from_fn::<f64, 5, _>(|i| {
                (smoothstep(
                    threshold - 0.2,
                    threshold + 0.25,
                    n_ao + (fbm[i] - 0.5) * 0.2,
                ) * amount)
                    .clamp(0.0, 1.0)
            });
            for (h, (&m, &f)) in fd_heights.iter_mut().zip(masks[1..].iter().zip(&fbm[1..])) {
                if m > 0.0 {
                    *h += (0.04 + 0.03 * (f - 0.5)) * m;
                }
            }
            if masks[0] == 0.0 {
                return (base, fd_heights);
            }
            (
                masks[0],
                [0.66, 0.61, 0.53],
                0.90,
                0.0,
                (0.04 + 0.03 * (fbm[0] - 0.5)) * masks[0],
            )
        }
        TopCoatKind::RustStreaks => {
            let side_upper_bias = 1.0 - (-n[2]).max(0.0) * 0.5;
            let curv_term = curv.max(0.0) * 0.45;
            let ao_term = (1.0 - ao) * 0.45;
            if ((1.0 + curv_term) + ao_term) * side_upper_bias < threshold - 0.15 - 1e-9 {
                return (base, fd_heights);
            }
            let p_rust = std::array::from_fn(|i| [p[i][0] * 3.5, p[i][1] * 3.5, p[i][2] * 0.55]);
            let fbm = fbm3_5::<4>(&p_rust, seed.wrapping_add(71));
            let masks = std::array::from_fn::<f64, 5, _>(|i| {
                let signal = (fbm[i] + curv_term + ao_term) * side_upper_bias;
                (smoothstep(threshold - 0.15, threshold + 0.25, signal) * amount).clamp(0.0, 1.0)
            });
            for (h, &m) in fd_heights.iter_mut().zip(&masks[1..]) {
                if m > 0.0 {
                    *h += -0.05 * m;
                }
            }
            if masks[0] == 0.0 {
                return (base, fd_heights);
            }
            (
                masks[0],
                [
                    (0.42 + 0.14 * fbm[0]).clamp(0.0, 1.0),
                    (0.17 + 0.09 * fbm[0]).clamp(0.0, 1.0),
                    0.07,
                ],
                0.84,
                0.08,
                -0.05 * masks[0],
            )
        }
    };

    (
        PbrSample {
            albedo: lerp_rgb(base.albedo, coat_albedo, mask0),
            roughness: lerp(base.roughness, coat_roughness, mask0).clamp(0.04, 1.0),
            metallic: lerp(base.metallic, coat_metallic, mask0).clamp(0.0, 1.0),
            height: base.height + height_delta0,
        },
        fd_heights,
    )
}

#[derive(Clone, Copy)]
struct PreparedDecal {
    kind: DecalKind,
    position: [f64; 3],
    normal: [f64; 3],
    right: [f64; 3],
    up: [f64; 3],
    inv_radius: f64,
    max_depth_dist: f64,
    depth: f64,
    opacity: f64,
    color: Option<[f64; 3]>,
    metallic: Option<f64>,
    roughness: Option<f64>,
    is_square: bool,
    seed: u32,
}

#[derive(Clone, Copy)]
struct DecalSample {
    mask: f64,
    albedo: [f64; 3],
    roughness: f64,
    metallic: f64,
    ao_factor: f64,
    height: f64,
}

fn prepare_decals(decals: &[DecalSpec], base_seed: u32) -> Vec<PreparedDecal> {
    decals
        .iter()
        .enumerate()
        .map(|(idx, decal)| {
            let n_raw = decal.normal.map(f64::from);
            let normal = normalize64(n_raw).unwrap_or([0.0, 0.0, 1.0]);
            let ref_up = if normal[2].abs() > 0.99 {
                [1.0, 0.0, 0.0]
            } else {
                [0.0, 0.0, 1.0]
            };
            let base_right = normalize64(cross(ref_up, normal)).unwrap_or([1.0, 0.0, 0.0]);
            let base_up = normalize64(cross(normal, base_right)).unwrap_or([0.0, 1.0, 0.0]);
            let (sin_r, cos_r) = f64::from(decal.rotation_deg).to_radians().sin_cos();
            let right = [
                base_right[0] * cos_r + base_up[0] * sin_r,
                base_right[1] * cos_r + base_up[1] * sin_r,
                base_right[2] * cos_r + base_up[2] * sin_r,
            ];
            let up = [
                -base_right[0] * sin_r + base_up[0] * cos_r,
                -base_right[1] * sin_r + base_up[1] * cos_r,
                -base_right[2] * sin_r + base_up[2] * cos_r,
            ];
            let radius = f64::from(decal.radius);
            PreparedDecal {
                kind: decal.kind,
                position: decal.position.map(f64::from),
                normal,
                right,
                up,
                inv_radius: 1.0 / radius,
                max_depth_dist: radius * 1.25,
                depth: f64::from(decal.depth),
                opacity: f64::from(decal.opacity),
                color: decal.color.map(|c| c.map(f64::from)),
                metallic: decal.metallic.map(f64::from),
                roughness: decal.roughness.map(f64::from),
                is_square: matches!(
                    decal.kind,
                    DecalKind::VentGrille | DecalKind::WarningStripe | DecalKind::PanelSeam
                ),
                seed: base_seed.wrapping_add((idx as u32).wrapping_mul(0x9E37_79B9)),
            }
        })
        .collect()
}

#[inline]
fn hash2_f64(ix: i32, iy: i32, seed: u32) -> f64 {
    let h = mix_hash(
        (ix as u32).wrapping_mul(0x9E37_79B1)
            ^ (iy as u32).wrapping_mul(0x85EB_CA77)
            ^ seed.wrapping_mul(0x27D4_EB2F),
    );
    f64::from(h) * (1.0 / 4_294_967_296.0)
}

#[inline]
fn noise2(x: f64, y: f64, seed: u32) -> f64 {
    let ix = x.floor() as i32;
    let iy = y.floor() as i32;
    let fx = fade(x - f64::from(ix));
    let fy = fade(y - f64::from(iy));
    let n00 = hash2_f64(ix, iy, seed);
    let n10 = hash2_f64(ix.wrapping_add(1), iy, seed);
    let n01 = hash2_f64(ix, iy.wrapping_add(1), seed);
    let n11 = hash2_f64(ix.wrapping_add(1), iy.wrapping_add(1), seed);
    lerp(lerp(n00, n10, fx), lerp(n01, n11, fx), fy)
}

#[inline]
fn fbm2<const OCTAVES: u32>(x: f64, y: f64, seed: u32) -> f64 {
    let mut sum = 0.0;
    let mut amp = 0.5;
    let mut norm = 0.0;
    let mut freq = 1.0;
    for oct in 0..OCTAVES {
        let oct_seed = seed.wrapping_add(oct.wrapping_mul(0x9E37_79B9));
        sum += amp * noise2(x * freq, y * freq, oct_seed);
        norm += amp;
        freq *= 2.07;
        amp *= 0.5;
    }
    if norm > 0.0 { sum / norm } else { 0.5 }
}

#[inline]
fn sd_rounded_box(u: f64, v: f64, bx: f64, by: f64, r: f64) -> f64 {
    let qx = u.abs() - (bx - r);
    let qy = v.abs() - (by - r);
    qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r
}

#[inline]
fn sd_segment(px: f64, py: f64, ax: f64, ay: f64, bx: f64, by: f64) -> f64 {
    let pax = px - ax;
    let pay = py - ay;
    let bax = bx - ax;
    let bay = by - ay;
    let denom = bax * bax + bay * bay;
    let h = if denom > 1e-12 {
        ((pax * bax + pay * bay) / denom).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (pax - bax * h).hypot(pay - bay * h)
}

#[inline]
fn sd_hex(u: f64, v: f64, r: f64) -> f64 {
    const KX: f64 = -0.866_025_403_784_438_6;
    const KY: f64 = 0.5;
    const KZ: f64 = 0.577_350_269_189_625_7;
    let mut px = u.abs();
    let mut py = v.abs();
    let d = 2.0 * (KX * px + KY * py).min(0.0);
    px -= d * KX;
    py -= d * KY;
    px -= px.clamp(-KZ * r, KZ * r);
    py -= r;
    px.hypot(py) * py.signum()
}

#[inline]
fn project_decal_point(
    decal: &PreparedDecal,
    p: [f64; 3],
    normal_fade: f64,
) -> Option<(f64, f64, f64)> {
    let d = sub64(p, decal.position);
    let dist_n = dot(d, decal.normal).abs();
    if dist_n >= decal.max_depth_dist {
        return None;
    }
    let u = dot(d, decal.right) * decal.inv_radius;
    let v = dot(d, decal.up) * decal.inv_radius;
    if decal.is_square {
        if u.abs() > 1.0 || v.abs() > 1.0 {
            return None;
        }
    } else if u * u + v * v > 1.25 {
        return None;
    }
    let depth_fade = 1.0 - smoothstep(decal.max_depth_dist * 0.7, decal.max_depth_dist, dist_n);
    Some((u, v, normal_fade * depth_fade))
}

#[inline]
fn bolt_ring_fields(u: f64, v: f64) -> (f64, f64, f64, f64, f64, f64) {
    let r = u.hypot(v);
    let plate_mask = 1.0 - smoothstep(0.88, 0.94, r);
    let bevel = 1.0 - smoothstep(0.82, 0.92, r);
    let groove = 1.0 - smoothstep(0.025, 0.065, (r - 0.44).abs());
    let inner_hub = 1.0 - smoothstep(0.36, 0.41, r);

    let sector = std::f64::consts::FRAC_PI_3;
    let theta = v.atan2(u);
    let nearest = (theta / sector).round() * sector;
    let (sb, cb) = nearest.sin_cos();
    let bu = (u * cb + v * sb) - 0.68;
    let bv = -u * sb + v * cb;
    let d_hex = sd_hex(bu, bv, 0.095);
    let bolt_head = 1.0 - smoothstep(-0.015, 0.02, d_hex);
    let bolt_bevel = 1.0 - smoothstep(-0.04, 0.02, d_hex);
    let bolt_cavity = (1.0 - smoothstep(0.0, 0.065, d_hex)) * (1.0 - bolt_head);
    let rim_cavity = (1.0 - smoothstep(0.0, 0.055, (r - 0.92).abs())) * (1.0 - bevel);

    let height =
        bevel * 0.14 - groove * 0.30 + inner_hub * 0.06 + bolt_bevel * 0.34 + bolt_head * 0.10;
    (
        plate_mask,
        groove,
        bolt_head,
        bolt_cavity,
        rim_cavity,
        height,
    )
}

#[inline]
fn vent_grille_fields(u: f64, v: f64) -> (f64, f64, f64, f64, f64) {
    let d_outer = sd_rounded_box(u, v, 0.88, 0.72, 0.10);
    let d_inner = sd_rounded_box(u, v, 0.76, 0.60, 0.06);
    let outer_mask = 1.0 - smoothstep(-0.02, 0.025, d_outer);
    let inner_mask = 1.0 - smoothstep(-0.02, 0.02, d_inner);
    let frame_bevel_h = outer_mask * (1.0 - smoothstep(-0.06, 0.015, d_outer)) * 0.18;

    let t = (v + 0.60) * (6.0 / 1.20);
    let frac = t.rem_euclid(1.0);
    let slat_ramp = smoothstep(0.15, 0.25, frac) * (1.0 - smoothstep(0.84, 0.94, frac));
    let slat_h = -0.22 + (frac - 0.5) * 0.36;
    let interior_h = lerp(-0.58, slat_h, slat_ramp);
    let height = frame_bevel_h * (1.0 - inner_mask) + interior_h * inner_mask;
    (outer_mask, inner_mask, slat_ramp, frac, height)
}

#[inline]
fn warning_stripe_fields(u: f64, v: f64, seed: u32) -> (f64, f64, f64, f64) {
    let d_box = sd_rounded_box(u, v, 0.92, 0.42, 0.03);
    let wear_n = fbm2::<3>(u * 6.5 + 11.3, v * 6.5 - 7.1, seed);
    let edge_factor = smoothstep(-0.14, 0.0, d_box);
    let chip_mask = smoothstep(0.58, 0.76, wear_n + edge_factor * 0.22) * edge_factor * 0.65;
    let base_mask = 1.0 - smoothstep(-0.015, 0.015, d_box);
    let mask = (base_mask * (1.0 - chip_mask)).clamp(0.0, 1.0);
    let diag = (u + v) * 3.8;
    let stripe_wave = (diag * std::f64::consts::PI).sin();
    let is_yellow = smoothstep(-0.08, 0.08, stripe_wave);
    let border = smoothstep(0.33, 0.36, v.abs());
    let yellow_mix = is_yellow * (1.0 - border);
    let height = mask * (0.06 + 0.05 * yellow_mix + 0.02 * (wear_n - 0.5));
    (mask, wear_n, yellow_mix, height)
}

#[inline]
fn crack_impact_fields(u: f64, v: f64, seed: u32) -> (f64, f64, f64) {
    let r = u.hypot(v);
    let theta = v.atan2(u);
    let rim_j = (fbm2::<3>(u * 5.0 + 3.1, v * 5.0 - 2.7, seed) - 0.5) * 0.08;
    let pit = 1.0 - smoothstep(0.14, 0.24, r + rim_j);
    let lip = smoothstep(0.18, 0.25, r + rim_j) * (1.0 - smoothstep(0.26, 0.38, r + rim_j)) * 0.25;

    let mut crack = 0.0_f64;
    for k in 0u32..6 {
        let h0 = f64::from(mix_hash(seed ^ k.wrapping_mul(0x9E37_79B1))) * (1.0 / 4_294_967_296.0);
        let h1 = f64::from(mix_hash(seed ^ k.wrapping_mul(0x85EB_CA77) ^ 0x1357_9BDF))
            * (1.0 / 4_294_967_296.0);
        let base_ang = f64::from(k) * (std::f64::consts::TAU / 6.0) + (h0 - 0.5) * 0.38;
        let ray_len = 0.68 + 0.28 * h1;
        let ang_diff = (theta - base_ang + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU)
            - std::f64::consts::PI;
        let jag = (fbm2::<3>(
            r * 5.5 + f64::from(k) * 7.3,
            f64::from(k) * 3.1 + 1.7,
            seed ^ 0x5A5A_1234,
        ) - 0.5)
            * 0.26
            * r.min(0.85);
        let perp = (ang_diff * r + jag * 0.35).abs();
        let half_w = (0.042 * (1.0 - r / ray_len).max(0.0)).max(0.008);
        let len_env = 1.0 - smoothstep(ray_len * 0.78, ray_len, r);
        let c_k = (1.0 - smoothstep(half_w * 0.4, half_w + 0.022, perp))
            * len_env
            * smoothstep(0.08, 0.18, r);
        crack = crack.max(c_k);
    }

    let fracture = pit.max(crack);
    let height = -0.60 * pit - 0.45 * crack * (1.0 - pit * 0.5) + lip * 0.14;
    (fracture, lip, height)
}

#[inline]
fn scorch_mark_fields(u: f64, v: f64, seed: u32) -> (f64, f64, f64, f64) {
    let r = u.hypot(v);
    let fbm_n = fbm2::<4>(u * 3.8 + 4.2, v * 3.8 - 6.1, seed);
    let fine_n = fbm2::<3>(u * 10.0 - 1.9, v * 10.0 + 3.4, seed ^ 0xBEEF_4242);
    let warped_r = r + (fbm_n - 0.5) * 0.42 + (fine_n - 0.5) * 0.12;
    let radial_cap = 1.0 - smoothstep(0.85, 1.08, r);
    let soot_mask = ((1.0 - smoothstep(0.18, 0.95, warped_r)) * radial_cap).clamp(0.0, 1.0);
    let core_mask = ((1.0 - smoothstep(0.05, 0.42, warped_r)) * radial_cap).clamp(0.0, 1.0);
    let height = -core_mask * (0.14 + 0.10 * fine_n);
    (soot_mask, core_mask, fine_n, height)
}

#[inline]
fn carved_rune_fields(u: f64, v: f64) -> (f64, f64, f64) {
    let d_diamond = ((u.abs() + v.abs()) * std::f64::consts::FRAC_1_SQRT_2 - 0.62).abs();
    let d_square = (u.abs().max(v.abs()) - 0.62).abs();
    let d_border = d_diamond.min(d_square);
    let d_staff = sd_segment(u, v, 0.0, -0.58, 0.0, 0.58);
    let d_bar1 = sd_segment(u, v, -0.32, 0.24, 0.32, 0.24);
    let d_bar2 = sd_segment(u, v, -0.24, -0.18, 0.24, -0.18);
    let d_diag1 = sd_segment(u, v, 0.0, 0.52, 0.26, 0.24);
    let d_diag2 = sd_segment(u, v, 0.0, -0.52, -0.26, -0.18);
    let d_rune = d_border
        .min(d_staff)
        .min(d_bar1)
        .min(d_bar2)
        .min(d_diag1)
        .min(d_diag2);
    let stroke = 1.0 - smoothstep(0.022, 0.055, d_rune);
    let bevel = (1.0 - smoothstep(0.045, 0.085, d_rune) - stroke).max(0.0);
    let height = -0.55 * stroke - 0.12 * bevel;
    (stroke, bevel, height)
}

#[inline]
fn panel_seam_fields(u: f64, v: f64) -> (f64, f64, f64, f64, f64) {
    let max_uv = u.abs().max(v.abs());
    let edge_d = (max_uv - 0.85).abs();
    let border_seam = 1.0 - smoothstep(0.018, 0.048, edge_d);
    let border_bevel = (1.0 - smoothstep(0.048, 0.090, edge_d)) * (1.0 - border_seam);

    let inside_plate = 1.0 - smoothstep(0.83, 0.86, max_uv);
    let cross_d = u.abs().min(v.abs());
    let cross_seam = (1.0 - smoothstep(0.014, 0.040, cross_d)) * inside_plate;
    let cross_bevel = (1.0 - smoothstep(0.040, 0.075, cross_d)) * inside_plate * (1.0 - cross_seam);

    let seam = border_seam.max(cross_seam);
    let bevel = border_bevel.max(cross_bevel);

    let rivet_d = (u.abs() - 0.68).hypot(v.abs() - 0.68);
    let rivet = 1.0 - smoothstep(0.045, 0.075, rivet_d);
    let rivet_cavity = (1.0 - smoothstep(0.070, 0.115, rivet_d)) * (1.0 - rivet);

    let height = -0.42 * seam - 0.10 * bevel + 0.32 * rivet;
    (seam, bevel, rivet, rivet_cavity, height)
}

#[inline]
fn eval_decal(decal: &PreparedDecal, u: f64, v: f64) -> DecalSample {
    match decal.kind {
        DecalKind::BoltRing => {
            let (plate_mask, groove, bolt_head, bolt_cavity, rim_cavity, height) =
                bolt_ring_fields(u, v);
            let base_col = decal.color.unwrap_or([0.56, 0.59, 0.63]);
            let bolt_col = scale_rgb(base_col, 1.18);
            let groove_col = scale_rgb(base_col, 0.40);
            let albedo = lerp_rgb(lerp_rgb(base_col, groove_col, groove), bolt_col, bolt_head);
            let metallic = decal
                .metallic
                .unwrap_or((0.85 + 0.07 * bolt_head - 0.30 * groove).clamp(0.0, 1.0));
            let roughness = decal
                .roughness
                .unwrap_or((0.32 - 0.06 * bolt_head + 0.28 * groove).clamp(0.04, 1.0));
            let cavity = (groove * 0.70 + bolt_cavity * 0.65 + rim_cavity * 0.45).clamp(0.0, 1.0);
            DecalSample {
                mask: plate_mask.max(bolt_head),
                albedo,
                roughness,
                metallic,
                ao_factor: 1.0 - cavity * 0.65,
                height,
            }
        }
        DecalKind::VentGrille => {
            let (outer_mask, inner_mask, slat_ramp, frac, height) = vent_grille_fields(u, v);
            let frame_col = decal.color.unwrap_or([0.34, 0.36, 0.39]);
            let slat_col = scale_rgb(frame_col, 0.62 + 0.28 * frac);
            let interior_col = lerp_rgb([0.04, 0.045, 0.05], slat_col, slat_ramp);
            let albedo = lerp_rgb(frame_col, interior_col, inner_mask);
            let metallic =
                decal
                    .metallic
                    .unwrap_or(lerp(0.75, 0.35, inner_mask * (1.0 - slat_ramp * 0.5)));
            let roughness =
                decal
                    .roughness
                    .unwrap_or(lerp(0.38, 0.78, inner_mask * (1.0 - slat_ramp * 0.6)));
            let ao_interior = lerp(0.24, 0.58, slat_ramp * (0.4 + 0.6 * frac));
            let ao_factor = lerp(1.0, ao_interior, inner_mask);
            DecalSample {
                mask: outer_mask,
                albedo,
                roughness,
                metallic,
                ao_factor,
                height,
            }
        }
        DecalKind::WarningStripe => {
            let (mask, wear_n, yellow_mix, height) = warning_stripe_fields(u, v, decal.seed);
            let yellow = decal.color.unwrap_or([0.88, 0.68, 0.08]);
            let charcoal = [0.08, 0.08, 0.09];
            let albedo = scale_rgb(lerp_rgb(charcoal, yellow, yellow_mix), 0.94 + 0.12 * wear_n);
            let metallic = decal.metallic.unwrap_or(0.04);
            let roughness = decal
                .roughness
                .unwrap_or((0.42 + 0.18 * wear_n).clamp(0.04, 1.0));
            DecalSample {
                mask,
                albedo,
                roughness,
                metallic,
                ao_factor: 1.0 - mask * 0.06,
                height,
            }
        }
        DecalKind::CrackImpact => {
            let (fracture, lip, height) = crack_impact_fields(u, v, decal.seed);
            let crack_col = decal.color.unwrap_or([0.11, 0.10, 0.10]);
            let lip_col = scale_rgb(crack_col, 2.2);
            let albedo = lerp_rgb(lip_col, crack_col, smoothstep(0.1, 0.5, fracture));
            let metallic = decal.metallic.unwrap_or(0.05);
            let roughness = decal.roughness.unwrap_or(0.85);
            DecalSample {
                mask: fracture.max(lip * 0.55),
                albedo,
                roughness,
                metallic,
                ao_factor: 1.0 - fracture * 0.70,
                height,
            }
        }
        DecalKind::ScorchMark => {
            let (soot_mask, core_mask, fine_n, height) = scorch_mark_fields(u, v, decal.seed);
            let core_col = decal.color.unwrap_or([0.06, 0.055, 0.05]);
            let fringe_col = [0.14, 0.11, 0.08];
            let albedo = lerp_rgb(fringe_col, core_col, core_mask);
            let metallic = decal.metallic.unwrap_or(0.0);
            let roughness = decal.roughness.unwrap_or(
                (0.94 - 0.04 * (1.0 - core_mask) + (fine_n - 0.5) * 0.04).clamp(0.04, 1.0),
            );
            DecalSample {
                mask: soot_mask,
                albedo,
                roughness,
                metallic,
                ao_factor: 1.0 - core_mask * 0.35 - soot_mask * 0.15,
                height,
            }
        }
        DecalKind::CarvedRune => {
            let (stroke, bevel, height) = carved_rune_fields(u, v);
            let albedo = decal.color.unwrap_or([0.12, 0.11, 0.11]);
            let metallic =
                decal
                    .metallic
                    .unwrap_or(if decal.color.is_some() { 0.65 } else { 0.15 });
            let roughness =
                decal
                    .roughness
                    .unwrap_or(if decal.color.is_some() { 0.35 } else { 0.78 });
            DecalSample {
                mask: stroke.max(bevel * 0.35),
                albedo,
                roughness,
                metallic,
                ao_factor: 1.0 - stroke * 0.65 - bevel * 0.25,
                height,
            }
        }
        DecalKind::PanelSeam => {
            let (seam, bevel, rivet, rivet_cavity, height) = panel_seam_fields(u, v);
            let seam_col = [0.07, 0.075, 0.08];
            let rivet_col = decal.color.unwrap_or([0.74, 0.77, 0.80]);
            let bevel_col = scale_rgb(rivet_col, 0.85);
            let albedo = lerp_rgb(lerp_rgb(bevel_col, seam_col, seam), rivet_col, rivet);
            let metallic = decal
                .metallic
                .unwrap_or(lerp(lerp(0.70, 0.20, seam), 0.88, rivet));
            let roughness = decal
                .roughness
                .unwrap_or(lerp(lerp(0.38, 0.78, seam), 0.28, rivet));
            let ao_factor =
                1.0 - (seam * 0.68 + bevel * 0.20 + rivet_cavity * 0.50).clamp(0.0, 0.75);
            DecalSample {
                mask: seam.max(rivet).max(bevel * 0.35),
                albedo,
                roughness,
                metallic,
                ao_factor,
                height,
            }
        }
    }
}

#[inline]
fn eval_decal_height(decal: &PreparedDecal, u: f64, v: f64) -> f64 {
    match decal.kind {
        DecalKind::BoltRing => bolt_ring_fields(u, v).5,
        DecalKind::VentGrille => vent_grille_fields(u, v).4,
        DecalKind::WarningStripe => warning_stripe_fields(u, v, decal.seed).3,
        DecalKind::CrackImpact => crack_impact_fields(u, v, decal.seed).2,
        DecalKind::ScorchMark => scorch_mark_fields(u, v, decal.seed).3,
        DecalKind::CarvedRune => carved_rune_fields(u, v).2,
        DecalKind::PanelSeam => panel_seam_fields(u, v).4,
    }
}

fn apply_decals(
    sample: &mut PbrSample,
    ao: &mut f64,
    pos: [f64; 3],
    n: [f64; 3],
    decals: &[PreparedDecal],
    mut decal_mask: u32,
) {
    while decal_mask != 0 {
        let di = decal_mask.trailing_zeros() as usize;
        decal_mask &= decal_mask - 1;
        let decal = &decals[di];
        if decal.opacity <= 0.0 {
            continue;
        }
        let ndotl = dot(n, decal.normal);
        if ndotl <= 0.25 {
            continue;
        }
        let normal_fade = smoothstep(0.25, 0.55, ndotl);
        let Some((u, v, fade)) = project_decal_point(decal, pos, normal_fade) else {
            continue;
        };
        let ds = eval_decal(decal, u, v);
        let weight = (fade * decal.opacity).clamp(0.0, 1.0);
        let blend = (ds.mask * weight).clamp(0.0, 1.0);
        if blend > 0.0 {
            sample.albedo = lerp_rgb(sample.albedo, ds.albedo, blend);
            sample.roughness = lerp(sample.roughness, ds.roughness, blend).clamp(0.04, 1.0);
            sample.metallic = lerp(sample.metallic, ds.metallic, blend).clamp(0.0, 1.0);
        }
        *ao = lerp(*ao, *ao * ds.ao_factor, weight).clamp(0.0, 1.0);
        sample.height += ds.height * decal.depth * weight;
    }
}

fn apply_decals_with_fd_heights(
    sample: &mut PbrSample,
    ao: &mut f64,
    fd_heights: &mut [f64; 4],
    pts: [[f64; 3]; 5],
    n: [f64; 3],
    decals: &[PreparedDecal],
    mut decal_mask: u32,
) {
    while decal_mask != 0 {
        let di = decal_mask.trailing_zeros() as usize;
        decal_mask &= decal_mask - 1;
        let decal = &decals[di];
        if decal.opacity <= 0.0 {
            continue;
        }
        let ndotl = dot(n, decal.normal);
        if ndotl <= 0.25 {
            continue;
        }
        let normal_fade = smoothstep(0.25, 0.55, ndotl);
        if let Some((u, v, fade)) = project_decal_point(decal, pts[0], normal_fade) {
            let ds = eval_decal(decal, u, v);
            let weight = (fade * decal.opacity).clamp(0.0, 1.0);
            let blend = (ds.mask * weight).clamp(0.0, 1.0);
            if blend > 0.0 {
                sample.albedo = lerp_rgb(sample.albedo, ds.albedo, blend);
                sample.roughness = lerp(sample.roughness, ds.roughness, blend).clamp(0.04, 1.0);
                sample.metallic = lerp(sample.metallic, ds.metallic, blend).clamp(0.0, 1.0);
            }
            *ao = lerp(*ao, *ao * ds.ao_factor, weight).clamp(0.0, 1.0);
            sample.height += ds.height * decal.depth * weight;
        }
        if decal.depth != 0.0 {
            for (h_slot, &p) in fd_heights.iter_mut().zip(&pts[1..]) {
                if let Some((u, v, fade)) = project_decal_point(decal, p, normal_fade) {
                    let weight = (fade * decal.opacity).clamp(0.0, 1.0);
                    *h_slot += eval_decal_height(decal, u, v) * decal.depth * weight;
                }
            }
        }
    }
}

/// Exact `(half, mul)` fixed-point reciprocal table for `((sum + count/2) / count) as u8`,
/// 100% bit-exact for all `sum in 0..=2040` (`8 * 255`) and `count in 1..=8`: `((sum + half) * mul) >> 16`.
const DILATE_DIV_LUT: [(u32, u32); 9] = [
    (0, 0),
    (0, 65_536),
    (1, 32_768),
    (1, 21_846),
    (2, 16_384),
    (2, 13_108),
    (3, 10_923),
    (3, 9_363),
    (4, 8_192),
];

type DilateUpdate = (usize, u16, u16, [[u8; 3]; 3]);

#[inline]
fn finish_three_averages(a0: [u32; 3], a1: [u32; 3], a2: [u32; 3], count: u32) -> [[u8; 3]; 3] {
    let (half, mul) = DILATE_DIV_LUT[count as usize];
    [
        [
            (((a0[0] + half) * mul) >> 16) as u8,
            (((a0[1] + half) * mul) >> 16) as u8,
            (((a0[2] + half) * mul) >> 16) as u8,
        ],
        [
            (((a1[0] + half) * mul) >> 16) as u8,
            (((a1[1] + half) * mul) >> 16) as u8,
            (((a1[2] + half) * mul) >> 16) as u8,
        ],
        [
            (((a2[0] + half) * mul) >> 16) as u8,
            (((a2[1] + half) * mul) >> 16) as u8,
            (((a2[2] + half) * mul) >> 16) as u8,
        ],
    ]
}

#[inline]
fn average_three_neighbors_u8(
    res: usize,
    x: usize,
    y: usize,
    filled: &[u8],
    bufs: [&[u8]; 3],
) -> Option<[[u8; 3]; 3]> {
    let [b0, b1, b2] = bufs;
    let y_lo = y.saturating_sub(1);
    let y_hi = (y + 1).min(res - 1);
    let x_lo = x.saturating_sub(1);
    let x_hi = (x + 1).min(res - 1);
    let mut count = 0u32;
    let mut a0 = [0u32; 3];
    let mut a1 = [0u32; 3];
    let mut a2 = [0u32; 3];

    for ny in y_lo..=y_hi {
        let row = ny * res;
        for nx in x_lo..=x_hi {
            if nx == x && ny == y {
                continue;
            }
            let nidx = row + nx;
            if filled[nidx] == 0 {
                continue;
            }
            count += 1;
            let off = nidx * 3;
            a0[0] += u32::from(b0[off]);
            a0[1] += u32::from(b0[off + 1]);
            a0[2] += u32::from(b0[off + 2]);
            a1[0] += u32::from(b1[off]);
            a1[1] += u32::from(b1[off + 1]);
            a1[2] += u32::from(b1[off + 2]);
            a2[0] += u32::from(b2[off]);
            a2[1] += u32::from(b2[off + 1]);
            a2[2] += u32::from(b2[off + 2]);
        }
    }
    if count == 0 {
        return None;
    }
    Some(finish_three_averages(a0, a1, a2, count))
}

#[inline]
fn average_three_neighbors_interior(
    res: usize,
    idx: usize,
    filled: &[u8],
    bufs: [&[u8]; 3],
) -> Option<[[u8; 3]; 3]> {
    let [b0, b1, b2] = bufs;
    let n0 = idx - res - 1;
    let n1 = idx - res;
    let n2 = idx - res + 1;
    let n3 = idx - 1;
    let n4 = idx + 1;
    let n5 = idx + res - 1;
    let n6 = idx + res;
    let n7 = idx + res + 1;
    let any = filled[n0]
        | filled[n1]
        | filled[n2]
        | filled[n3]
        | filled[n4]
        | filled[n5]
        | filled[n6]
        | filled[n7];
    if any == 0 {
        return None;
    }
    let mut count = 0u32;
    let mut a0 = [0u32; 3];
    let mut a1 = [0u32; 3];
    let mut a2 = [0u32; 3];
    for nidx in [n0, n1, n2, n3, n4, n5, n6, n7] {
        if filled[nidx] == 0 {
            continue;
        }
        count += 1;
        let off = nidx * 3;
        a0[0] += u32::from(b0[off]);
        a0[1] += u32::from(b0[off + 1]);
        a0[2] += u32::from(b0[off + 2]);
        a1[0] += u32::from(b1[off]);
        a1[1] += u32::from(b1[off + 1]);
        a1[2] += u32::from(b1[off + 2]);
        a2[0] += u32::from(b2[off]);
        a2[1] += u32::from(b2[off + 1]);
        a2[2] += u32::from(b2[off + 2]);
    }
    Some(finish_three_averages(a0, a1, a2, count))
}

fn dilate_four_maps(
    res: usize,
    passes: u32,
    workers: usize,
    filled: &mut [u8],
    buffers: [&mut [u8]; 4],
) {
    if passes == 0 || res == 0 {
        return;
    }
    // `buffers[3]` (AO) is bit-identical to `[buffers[1][0]; 3]` (`mr.r`) on every filled texel,
    // so averaging the first 3 buffers and replicating `vals[1][0]` into `buffers[3]` is 100%
    // bit-exact while eliminating 25% of neighbor reads and arithmetic.
    let scan_rows = |y0: usize,
                     y1: usize,
                     filled_ref: &[u8],
                     bufs: [&[u8]; 3]|
     -> Vec<DilateUpdate> {
        let mut local = Vec::with_capacity((y1 - y0).saturating_mul(32));
        for y in y0..y1 {
            let row = y * res;
            let y16 = y as u16;
            if y > 0 && y + 1 < res && res >= 3 {
                if filled_ref[row] == 0
                    && let Some(vals) = average_three_neighbors_u8(res, 0, y, filled_ref, bufs)
                {
                    local.push((row, 0, y16, vals));
                }
                for x in 1..res - 1 {
                    let idx = row + x;
                    if filled_ref[idx] != 0 {
                        continue;
                    }
                    if let Some(vals) = average_three_neighbors_interior(res, idx, filled_ref, bufs)
                    {
                        local.push((idx, x as u16, y16, vals));
                    }
                }
                let last_x = res - 1;
                if filled_ref[row + last_x] == 0
                    && let Some(vals) = average_three_neighbors_u8(res, last_x, y, filled_ref, bufs)
                {
                    local.push((row + last_x, last_x as u16, y16, vals));
                }
            } else {
                for x in 0..res {
                    let idx = row + x;
                    if filled_ref[idx] != 0 {
                        continue;
                    }
                    if let Some(vals) = average_three_neighbors_u8(res, x, y, filled_ref, bufs) {
                        local.push((idx, x as u16, y16, vals));
                    }
                }
            }
        }
        local
    };

    let dil_workers = workers.min(8);
    let mut updates: Vec<DilateUpdate> = if dil_workers > 1 && res >= 256 {
        let filled_ref: &[u8] = filled;
        let ro_bufs: [&[u8]; 3] = [&*buffers[0], &*buffers[1], &*buffers[2]];
        let stripes = dil_workers.min(res);
        let rows_per_stripe = res.div_ceil(stripes);
        let stripe_results: Vec<Vec<DilateUpdate>> = std::thread::scope(|scope| {
            let handles: Vec<_> = (1..stripes)
                .map(|s| {
                    let y0 = s * rows_per_stripe;
                    let y1 = (y0 + rows_per_stripe).min(res);
                    scope.spawn(move || scan_rows(y0, y1, filled_ref, ro_bufs))
                })
                .collect();
            let mut results = Vec::with_capacity(stripes);
            results.push(scan_rows(0, rows_per_stripe.min(res), filled_ref, ro_bufs));
            for h in handles {
                results.push(h.join().expect("dilate_four_maps pass0 worker panicked"));
            }
            results
        });
        let total_updates: usize = stripe_results.iter().map(Vec::len).sum();
        let mut merged = Vec::with_capacity(total_updates);
        for chunk in stripe_results {
            merged.extend(chunk);
        }
        merged
    } else {
        let ro_bufs: [&[u8]; 3] = [&*buffers[0], &*buffers[1], &*buffers[2]];
        scan_rows(0, res, filled, ro_bufs)
    };

    if updates.is_empty() {
        return;
    }
    for &(idx, _, _, vals) in &updates {
        filled[idx] = 1;
        let off = idx * 3;
        buffers[0][off..off + 3].copy_from_slice(&vals[0]);
        buffers[1][off..off + 3].copy_from_slice(&vals[1]);
        buffers[2][off..off + 3].copy_from_slice(&vals[2]);
        let ao = vals[1][0];
        buffers[3][off] = ao;
        buffers[3][off + 1] = ao;
        buffers[3][off + 2] = ao;
    }
    if passes == 1 {
        return;
    }

    // Subsequent passes: use `filled[idx] == 2` as an in-place queued marker (zero extra allocation),
    // clearing queued markers back to 0 before neighbor averaging so `filled` holds only 0/1.
    let mut candidates = Vec::<(usize, u16, u16)>::with_capacity(updates.len().saturating_mul(2));
    for _ in 1..passes {
        candidates.clear();
        for &(idx, x16, y16, _) in &updates {
            let x = usize::from(x16);
            let y = usize::from(y16);
            if x > 0 && x + 1 < res && y > 0 && y + 1 < res {
                let nbs = [
                    (idx - res - 1, x16 - 1, y16 - 1),
                    (idx - res, x16, y16 - 1),
                    (idx - res + 1, x16 + 1, y16 - 1),
                    (idx - 1, x16 - 1, y16),
                    (idx + 1, x16 + 1, y16),
                    (idx + res - 1, x16 - 1, y16 + 1),
                    (idx + res, x16, y16 + 1),
                    (idx + res + 1, x16 + 1, y16 + 1),
                ];
                for (nidx, nx, ny) in nbs {
                    if filled[nidx] == 0 {
                        filled[nidx] = 2;
                        candidates.push((nidx, nx, ny));
                    }
                }
            } else {
                let y_lo = y.saturating_sub(1);
                let y_hi = (y + 1).min(res - 1);
                let x_lo = x.saturating_sub(1);
                let x_hi = (x + 1).min(res - 1);
                for ny in y_lo..=y_hi {
                    let row = ny * res;
                    for nx in x_lo..=x_hi {
                        let nidx = row + nx;
                        if filled[nidx] == 0 {
                            filled[nidx] = 2;
                            candidates.push((nidx, nx as u16, ny as u16));
                        }
                    }
                }
            }
        }
        if candidates.is_empty() {
            break;
        }
        for &(idx, _, _) in &candidates {
            filled[idx] = 0;
        }
        updates.clear();
        let ro_bufs: [&[u8]; 3] = [&*buffers[0], &*buffers[1], &*buffers[2]];
        if dil_workers > 1 && candidates.len() >= 4_096 {
            let filled_ref: &[u8] = filled;
            let chunk_size = candidates.len().div_ceil(dil_workers);
            let eval_chunk = |chunk: &[(usize, u16, u16)]| {
                let mut local = Vec::with_capacity(chunk.len());
                for &(idx, x16, y16) in chunk {
                    let x = usize::from(x16);
                    let y = usize::from(y16);
                    let vals = if y > 0 && y + 1 < res && x > 0 && x + 1 < res {
                        average_three_neighbors_interior(res, idx, filled_ref, ro_bufs)
                    } else {
                        average_three_neighbors_u8(res, x, y, filled_ref, ro_bufs)
                    };
                    if let Some(vals) = vals {
                        local.push((idx, x16, y16, vals));
                    }
                }
                local
            };
            let chunk_results: Vec<Vec<DilateUpdate>> = std::thread::scope(|scope| {
                let mut chunks = candidates.chunks(chunk_size);
                let first = chunks.next().unwrap_or(&[]);
                let handles: Vec<_> = chunks
                    .map(|chunk| scope.spawn(move || eval_chunk(chunk)))
                    .collect();
                let mut results = Vec::with_capacity(handles.len() + 1);
                results.push(eval_chunk(first));
                for h in handles {
                    results.push(h.join().expect("dilate_four_maps frontier worker panicked"));
                }
                results
            });
            for chunk in chunk_results {
                updates.extend(chunk);
            }
        } else {
            for &(idx, x16, y16) in &candidates {
                let x = usize::from(x16);
                let y = usize::from(y16);
                let vals = if y > 0 && y + 1 < res && x > 0 && x + 1 < res {
                    average_three_neighbors_interior(res, idx, filled, ro_bufs)
                } else {
                    average_three_neighbors_u8(res, x, y, filled, ro_bufs)
                };
                if let Some(vals) = vals {
                    updates.push((idx, x16, y16, vals));
                }
            }
        }
        if updates.is_empty() {
            break;
        }
        for &(idx, _, _, vals) in &updates {
            filled[idx] = 1;
            let off = idx * 3;
            buffers[0][off..off + 3].copy_from_slice(&vals[0]);
            buffers[1][off..off + 3].copy_from_slice(&vals[1]);
            buffers[2][off..off + 3].copy_from_slice(&vals[2]);
            let ao = vals[1][0];
            buffers[3][off] = ao;
            buffers[3][off + 1] = ao;
            buffers[3][off + 2] = ao;
        }
    }
}

fn encode_rgb_png(resolution: u32, rgb: &[u8]) -> Result<Vec<u8>, ModelError> {
    let mut bytes = Vec::with_capacity((rgb.len() / 4).max(256));
    {
        let mut encoder = png::Encoder::new(&mut bytes, resolution, resolution);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder
            .write_header()
            .map_err(|e| invalid(format!("failed to write PNG header: {e}")))?;
        writer
            .write_image_data(rgb)
            .map_err(|e| invalid(format!("failed to encode PNG image: {e}")))?;
    }
    Ok(bytes)
}

fn validate_color_opt(color: Option<[f32; 3]>, field: &str) -> Result<(), ModelError> {
    if let Some(c) = color
        && c.iter()
            .any(|ch| !ch.is_finite() || !(0.0..=1.0).contains(ch))
    {
        return Err(invalid(format!(
            "material synth {field} channels must be finite in 0.0..=1.0"
        )));
    }
    Ok(())
}

fn validate_synth_options(options: &MaterialSynthOptions) -> Result<(), ModelError> {
    if !(64..=1024).contains(&options.resolution) {
        return Err(invalid("material synth resolution must be in 64..=1024"));
    }
    if !options.scale.is_finite() || !(0.1..=64.0).contains(&options.scale) {
        return Err(invalid("material synth scale must be finite in 0.1..=64.0"));
    }
    if !options.wear_amount.is_finite() || !(0.0..=1.0).contains(&options.wear_amount) {
        return Err(invalid(
            "material synth wear_amount must be finite in 0.0..=1.0",
        ));
    }
    if !options.grime_amount.is_finite() || !(0.0..=1.0).contains(&options.grime_amount) {
        return Err(invalid(
            "material synth grime_amount must be finite in 0.0..=1.0",
        ));
    }
    if !options.bump_strength.is_finite() || !(0.0..=2.0).contains(&options.bump_strength) {
        return Err(invalid(
            "material synth bump_strength must be finite in 0.0..=2.0",
        ));
    }
    if !options.roughness_bias.is_finite() || !(-0.5..=0.5).contains(&options.roughness_bias) {
        return Err(invalid(
            "material synth roughness_bias must be finite in -0.5..=0.5",
        ));
    }
    if !(4..=64).contains(&options.ao_samples) {
        return Err(invalid("material synth ao_samples must be in 4..=64"));
    }
    if options.dilation_px > 16 {
        return Err(invalid("material synth dilation_px must be in 0..=16"));
    }
    if !options.top_coat_amount.is_finite() || !(0.0..=1.0).contains(&options.top_coat_amount) {
        return Err(invalid(
            "material synth top_coat_amount must be finite in 0.0..=1.0",
        ));
    }
    if !options.top_coat_threshold.is_finite()
        || !(-1.0..=1.0).contains(&options.top_coat_threshold)
    {
        return Err(invalid(
            "material synth top_coat_threshold must be finite in -1.0..=1.0",
        ));
    }
    validate_color_opt(options.base_color, "base_color")?;
    validate_color_opt(options.secondary_color, "secondary_color")?;
    if options.decals.len() > 32 {
        return Err(invalid("material synth decals supports at most 32 entries"));
    }
    for (idx, decal) in options.decals.iter().enumerate() {
        if decal.position.iter().any(|v| !v.is_finite()) {
            return Err(invalid(format!(
                "material synth decals[{idx}].position must be finite"
            )));
        }
        if decal.normal.iter().any(|v| !v.is_finite()) {
            return Err(invalid(format!(
                "material synth decals[{idx}].normal must be finite"
            )));
        }
        let n64 = decal.normal.map(f64::from);
        let n_len = dot(n64, n64).sqrt();
        if !n_len.is_finite() || n_len <= 1e-6 {
            return Err(invalid(format!(
                "material synth decals[{idx}].normal must have length > 1e-6"
            )));
        }
        if !decal.radius.is_finite() || decal.radius <= 0.0 || decal.radius > 1e4 {
            return Err(invalid(format!(
                "material synth decals[{idx}].radius must be finite in (0.0, 1e4]"
            )));
        }
        if !decal.rotation_deg.is_finite() {
            return Err(invalid(format!(
                "material synth decals[{idx}].rotation_deg must be finite"
            )));
        }
        if !decal.depth.is_finite() || !(-1.0..=1.0).contains(&decal.depth) {
            return Err(invalid(format!(
                "material synth decals[{idx}].depth must be finite in -1.0..=1.0"
            )));
        }
        if !decal.opacity.is_finite() || !(0.0..=1.0).contains(&decal.opacity) {
            return Err(invalid(format!(
                "material synth decals[{idx}].opacity must be finite in 0.0..=1.0"
            )));
        }
        validate_color_opt(decal.color, &format!("decals[{idx}].color"))?;
        if let Some(m) = decal.metallic
            && (!m.is_finite() || !(0.0..=1.0).contains(&m))
        {
            return Err(invalid(format!(
                "material synth decals[{idx}].metallic must be finite in 0.0..=1.0"
            )));
        }
        if let Some(r) = decal.roughness
            && (!r.is_finite() || !(0.0..=1.0).contains(&r))
        {
            return Err(invalid(format!(
                "material synth decals[{idx}].roughness must be finite in 0.0..=1.0"
            )));
        }
    }
    Ok(())
}

/// Synthesize deterministic procedural PBR texture maps (albedo, metallic-roughness,
/// tangent-space detail normal, ambient occlusion) into UV0 space as RGB 8-bit PNGs.
pub fn synthesize_pbr_material(
    mesh: &PolyMesh,
    options: &MaterialSynthOptions,
) -> Result<SynthesizedMaterialMaps, ModelError> {
    synthesize_pbr_material_with_workers(mesh, options, worker_count())
}

fn synthesize_pbr_material_with_workers(
    mesh: &PolyMesh,
    options: &MaterialSynthOptions,
    workers: usize,
) -> Result<SynthesizedMaterialMaps, ModelError> {
    validate_synth_options(options)?;
    if mesh.faces.is_empty() || mesh.vertices.is_empty() {
        return Err(invalid("material synthesis requires a nonempty mesh"));
    }
    validate(mesh)?;

    let (triangulation, corner_normals) = crate::shading::triangulate_with_corner_normals(mesh)?;
    let tri_count = triangulation.mesh.triangles.len();
    if tri_count == 0 || corner_normals.len() != tri_count {
        return Err(invalid(
            "material synthesis triangulation/attribute count mismatch",
        ));
    }

    let (bbox_center, bbox_diag) = mesh_bbox(&triangulation.mesh.positions);
    let safe_diag = bbox_diag.max(1e-4);
    let inv_diag = 1.0 / safe_diag;
    let ao_radius = (0.35 * safe_diag).max(1e-4);
    let ray_eps = 1e-4 * bbox_diag.max(1e-3);
    let eps_norm = 0.004_f64;
    let eps_world = eps_norm * safe_diag;

    let workers = workers.clamp(1, 16);
    let (bvh, vertex_curvatures) = if workers > 1 {
        std::thread::scope(|scope| {
            let curv_handle = scope.spawn(|| compute_vertex_curvatures(mesh, &triangulation));
            let bvh = build_mesh_bvh(&triangulation);
            let curv = curv_handle.join().expect("curvature worker panicked");
            curv.map(|c| (bvh, c))
        })?
    } else {
        (
            build_mesh_bvh(&triangulation),
            compute_vertex_curvatures(mesh, &triangulation)?,
        )
    };
    let hemi_dirs = cosine_hemisphere_samples(options.ao_samples);

    let ctx = EvalContext {
        preset: options.preset,
        scale: f64::from(options.scale),
        seed: options.seed,
        base_color: options.base_color.map(|c| c.map(f64::from)),
        secondary_color: options.secondary_color.map(|c| c.map(f64::from)),
        wear_amount: f64::from(options.wear_amount),
        grime_amount: f64::from(options.grime_amount),
        roughness_bias: f64::from(options.roughness_bias),
        top_coat: options.top_coat,
        top_coat_amount: f64::from(options.top_coat_amount),
        top_coat_threshold: f64::from(options.top_coat_threshold),
    };
    let prepared_decals = prepare_decals(&options.decals, options.seed);
    let decal_reaches: Vec<f64> = prepared_decals
        .iter()
        .map(|d| 1.92 / d.inv_radius + eps_world + 1e-6)
        .collect();
    let bump_strength = f64::from(options.bump_strength);
    let inv_two_eps = 1.0 / (2.0 * eps_norm);

    let res = options.resolution as usize;
    let res_f = f64::from(options.resolution);
    let total_texels = res * res;
    // Small L1-resident row bands balance uneven UV island density and AO ray cost across workers.
    let rows_per_band = if workers <= 1 {
        res
    } else if res <= 256 {
        4usize.min(res)
    } else {
        8usize.min(res)
    };
    let band_count = res.div_ceil(rows_per_band);

    let texel_coords: Vec<f64> = (0..res).map(|i| (i as f64 + 0.5) / res_f).collect();
    let res_i = res as i64;
    let mut raster_tris = Vec::with_capacity(tri_count);
    let mut tri_data = Vec::with_capacity(tri_count);
    let mut band_bins: Vec<Vec<u32>> = vec![Vec::new(); band_count];

    for (ti, tri) in triangulation.mesh.triangles.iter().enumerate() {
        let idx0 = tri[0] as usize;
        let idx1 = tri[1] as usize;
        let idx2 = tri[2] as usize;
        let p0 = triangulation.mesh.positions[idx0].map(f64::from);
        let p1 = triangulation.mesh.positions[idx1].map(f64::from);
        let p2 = triangulation.mesh.positions[idx2].map(f64::from);
        let e1 = sub64(p1, p0);
        let e2 = sub64(p2, p0);
        let Some(n_g) = normalize64(cross(e1, e2)) else {
            continue;
        };

        let uv = triangulation.mesh.corner_uvs[ti];
        let uv0 = [f64::from(uv[0][0]), f64::from(uv[0][1])];
        let uv1 = [f64::from(uv[1][0]), f64::from(uv[1][1])];
        let uv2 = [f64::from(uv[2][0]), f64::from(uv[2][1])];

        let du1 = uv1[0] - uv0[0];
        let dv1 = uv1[1] - uv0[1];
        let du2 = uv2[0] - uv0[0];
        let dv2 = uv2[1] - uv0[1];
        let denom = du1 * dv2 - dv1 * du2;
        if denom.abs() <= 1e-14 {
            continue;
        }
        let inv_denom = 1.0 / denom;

        let min_u = uv0[0].min(uv1[0]).min(uv2[0]);
        let max_u = uv0[0].max(uv1[0]).max(uv2[0]);
        let min_v = uv0[1].min(uv1[1]).min(uv2[1]);
        let max_v = uv0[1].max(uv1[1]).max(uv2[1]);
        if max_u < 0.0 || min_u > 1.0 || max_v < 0.0 || min_v > 1.0 {
            continue;
        }

        let x_min = ((min_u * res_f).floor() as i64 - 1).clamp(0, res_i - 1) as usize;
        let x_max = ((max_u * res_f).ceil() as i64 + 1).clamp(0, res_i - 1) as usize;
        let y_min = ((min_v * res_f).floor() as i64 - 1).clamp(0, res_i - 1) as usize;
        let y_max = ((max_v * res_f).ceil() as i64 + 1).clamp(0, res_i - 1) as usize;

        let (basis_u, basis_v) = orthonormal_basis(n_g);
        let dp_du = [
            (e1[0] * dv2 - e2[0] * dv1) * inv_denom,
            (e1[1] * dv2 - e2[1] * dv1) * inv_denom,
            (e1[2] * dv2 - e2[2] * dv1) * inv_denom,
        ];
        let dp_dv = [
            (e2[0] * du1 - e1[0] * du2) * inv_denom,
            (e2[1] * du1 - e1[1] * du2) * inv_denom,
            (e2[2] * du1 - e1[2] * du2) * inv_denom,
        ];
        let proj_g = dot(dp_du, n_g);
        let tri_t_orth = [
            dp_du[0] - n_g[0] * proj_g,
            dp_du[1] - n_g[1] * proj_g,
            dp_du[2] - n_g[2] * proj_g,
        ];
        let tri_t = normalize64(tri_t_orth).unwrap_or(basis_u);
        let tri_sign = if dot(cross(n_g, tri_t), dp_dv) < 0.0 {
            -1.0
        } else {
            1.0
        };

        let ns0 = corner_normals[ti][0].map(f64::from);
        let ns1 = corner_normals[ti][1].map(f64::from);
        let ns2 = corner_normals[ti][2].map(f64::from);

        let mut decal_mask = 0u32;
        if !prepared_decals.is_empty() {
            let tri_min = [
                p0[0].min(p1[0]).min(p2[0]),
                p0[1].min(p1[1]).min(p2[1]),
                p0[2].min(p1[2]).min(p2[2]),
            ];
            let tri_max = [
                p0[0].max(p1[0]).max(p2[0]),
                p0[1].max(p1[1]).max(p2[1]),
                p0[2].max(p1[2]).max(p2[2]),
            ];
            for (di, (decal, &reach)) in
                prepared_decals.iter().zip(decal_reaches.iter()).enumerate()
            {
                if decal.opacity <= 0.0 {
                    continue;
                }
                if decal.position[0] < tri_min[0] - reach
                    || decal.position[0] > tri_max[0] + reach
                    || decal.position[1] < tri_min[1] - reach
                    || decal.position[1] > tri_max[1] + reach
                    || decal.position[2] < tri_min[2] - reach
                    || decal.position[2] > tri_max[2] + reach
                {
                    continue;
                }
                if dot(ns0, decal.normal) > 0.0
                    || dot(ns1, decal.normal) > 0.0
                    || dot(ns2, decal.normal) > 0.0
                    || dot(n_g, decal.normal) > 0.0
                {
                    decal_mask |= 1u32 << di;
                }
            }
        }

        let slot = raster_tris.len() as u32;
        raster_tris.push(RasterTri {
            uv0,
            du1,
            dv1,
            du2,
            dv2,
            inv_denom,
            x_min,
            x_max,
            y_min,
            y_max,
        });
        tri_data.push(SynthTriData {
            p0,
            p1,
            p2,
            n_g,
            basis_u,
            basis_v,
            ns0,
            ns1,
            ns2,
            k: [
                vertex_curvatures[idx0],
                vertex_curvatures[idx1],
                vertex_curvatures[idx2],
            ],
            tri_t,
            tri_sign,
            decal_mask,
        });

        let band_lo = y_min / rows_per_band;
        let band_hi = y_max / rows_per_band;
        for bin in &mut band_bins[band_lo..=band_hi] {
            bin.push(slot);
        }
    }

    let mut filled = vec![0u8; total_texels];
    let mut albedo_buf = vec![0u8; total_texels * 3];
    let mut mr_buf = vec![0u8; total_texels * 3];
    let mut norm_buf = vec![0u8; total_texels * 3];
    let mut ao_buf = vec![0u8; total_texels * 3];
    let mut row_sums = vec![[0.0_f64; 3]; res];

    // Fused multi-core Pass 1 (deterministic UV rasterization per band) + Pass 2 (AO, 3D PBR, FD normals).
    let bvh_ref = &bvh;
    let hemi_dirs = hemi_dirs.as_slice();
    let prepared_decals = prepared_decals.as_slice();
    let raster_tris = raster_tris.as_slice();
    let tri_data = tri_data.as_slice();
    let texel_coords = texel_coords.as_slice();
    let band_texels = rows_per_band * res;
    let band_bytes = band_texels * 3;

    #[allow(clippy::too_many_arguments)]
    let process_band = |y_start: usize,
                        band_tris: &[u32],
                        filled_slice: &mut [u8],
                        sums_chunk: &mut [[f64; 3]],
                        albedo_slice: &mut [u8],
                        mr_slice: &mut [u8],
                        norm_slice: &mut [u8],
                        ao_slice: &mut [u8],
                        band_hits: &mut [TexelHit]|
     -> usize {
        let band_rows = sums_chunk.len();
        let y_end = y_start + band_rows;
        let hit_len_cur = band_rows * res;
        band_hits[..hit_len_cur].fill(TexelHit::EMPTY);
        let mut band_rasterized = 0usize;

        for &slot in band_tris {
            let rt = &raster_tris[slot as usize];
            let y_lo = rt.y_min.max(y_start);
            let y_hi = rt.y_max.min(y_end - 1);
            for y in y_lo..=y_hi {
                let pv = texel_coords[y];
                let dv = pv - rt.uv0[1];
                let dv_du2 = dv * rt.du2;
                let du1_dv = rt.du1 * dv;
                let local_row = (y - y_start) * res;
                let mut entered = false;
                for (x, &pu) in texel_coords
                    .iter()
                    .enumerate()
                    .take(rt.x_max + 1)
                    .skip(rt.x_min)
                {
                    let local_idx = local_row + x;
                    if filled_slice[local_idx] != 0 {
                        continue;
                    }
                    let du = pu - rt.uv0[0];
                    let w1 = (du * rt.dv2 - dv_du2) * rt.inv_denom;
                    let w2 = (du1_dv - rt.dv1 * du) * rt.inv_denom;
                    let w0 = 1.0 - w1 - w2;
                    if w0 < -1e-4 || w1 < -1e-4 || w2 < -1e-4 {
                        if entered {
                            break;
                        }
                        continue;
                    }
                    entered = true;
                    let c0 = w0.max(0.0);
                    let c1 = w1.max(0.0);
                    let c2 = w2.max(0.0);
                    let w_sum = c0 + c1 + c2;
                    let (b0, b1, b2) = if w_sum > 0.0 {
                        (c0 / w_sum, c1 / w_sum, c2 / w_sum)
                    } else {
                        (1.0 / 3.0, 1.0 / 3.0, 1.0 / 3.0)
                    };
                    filled_slice[local_idx] = 1;
                    band_rasterized += 1;
                    band_hits[local_idx] = TexelHit {
                        tri: slot,
                        b0,
                        b1,
                        b2,
                    };
                }
            }
        }

        for (local_y, row_sum_slot) in sums_chunk.iter_mut().enumerate() {
            let y = y_start + local_y;
            let local_row = local_y * res;
            let mut row_ao = 0.0_f64;
            let mut row_rough = 0.0_f64;
            let mut row_metal = 0.0_f64;

            for x in 0..res {
                let local_idx = local_row + x;
                let local_off = local_idx * 3;
                let hit = band_hits[local_idx];
                if hit.tri == u32::MAX {
                    albedo_slice[local_off] = 128;
                    albedo_slice[local_off + 1] = 128;
                    albedo_slice[local_off + 2] = 128;
                    mr_slice[local_off] = 255;
                    mr_slice[local_off + 1] = 180;
                    mr_slice[local_off + 2] = 0;
                    norm_slice[local_off] = 128;
                    norm_slice[local_off + 1] = 128;
                    norm_slice[local_off + 2] = 255;
                    ao_slice[local_off] = 255;
                    ao_slice[local_off + 1] = 255;
                    ao_slice[local_off + 2] = 255;
                    continue;
                }
                let td = &tri_data[hit.tri as usize];
                let (b0, b1, b2) = (hit.b0, hit.b1, hit.b2);

                let pos = [
                    b0 * td.p0[0] + b1 * td.p1[0] + b2 * td.p2[0],
                    b0 * td.p0[1] + b1 * td.p1[1] + b2 * td.p2[1],
                    b0 * td.p0[2] + b1 * td.p1[2] + b2 * td.p2[2],
                ];
                let n_s = normalize64([
                    b0 * td.ns0[0] + b1 * td.ns1[0] + b2 * td.ns2[0],
                    b0 * td.ns0[1] + b1 * td.ns1[1] + b2 * td.ns2[1],
                    b0 * td.ns0[2] + b1 * td.ns1[2] + b2 * td.ns2[2],
                ])
                .unwrap_or(td.n_g);
                let curv = (b0 * td.k[0] + b1 * td.k[1] + b2 * td.k[2]).clamp(-1.0, 1.0);

                // Exact cosine-weighted hemisphere AO via BVH.
                let origin = add64(pos, scale64(td.n_g, ray_eps));
                let (sin_a, cos_a) = texel_angle(x as u32, y as u32, ctx.seed).sin_cos();
                let u_rot = [
                    td.basis_u[0] * cos_a + td.basis_v[0] * sin_a,
                    td.basis_u[1] * cos_a + td.basis_v[1] * sin_a,
                    td.basis_u[2] * cos_a + td.basis_v[2] * sin_a,
                ];
                let v_rot = [
                    -td.basis_u[0] * sin_a + td.basis_v[0] * cos_a,
                    -td.basis_u[1] * sin_a + td.basis_v[1] * cos_a,
                    -td.basis_u[2] * sin_a + td.basis_v[2] * cos_a,
                ];
                let mut vis_sum = 0.0_f64;
                for &[lx, ly, lz] in hemi_dirs {
                    let dir = [
                        u_rot[0] * lx + v_rot[0] * ly + td.n_g[0] * lz,
                        u_rot[1] * lx + v_rot[1] * ly + td.n_g[1] * lz,
                        u_rot[2] * lx + v_rot[2] * ly + td.n_g[2] * lz,
                    ];
                    if let Some(hit_t) = bvh_ref.closest_hit(origin, dir, 1e-9, ao_radius) {
                        let atten = (1.0 - hit_t / ao_radius).clamp(0.0, 1.0);
                        vis_sum += 1.0 - atten;
                    } else {
                        vis_sum += 1.0;
                    }
                }
                let mut ao = (vis_sum / hemi_dirs.len() as f64).clamp(0.0, 1.0);

                let pos_norm = to_norm_pos(pos, bbox_center, inv_diag);
                let (sample, ts_n) = if bump_strength > 0.0 {
                    // Orthonormal tangent basis (t, b, n_s) with degenerate fallback.
                    let proj_s = dot(td.tri_t, n_s);
                    let t_orth = [
                        td.tri_t[0] - n_s[0] * proj_s,
                        td.tri_t[1] - n_s[1] * proj_s,
                        td.tri_t[2] - n_s[2] * proj_s,
                    ];
                    let t_vec = normalize64(t_orth).unwrap_or_else(|| orthonormal_basis(n_s).0);
                    let b_vec = scale64(cross(n_s, t_vec), td.tri_sign);
                    let dt = scale64(t_vec, eps_world);
                    let db = scale64(b_vec, eps_world);
                    let p_tp = add64(pos, dt);
                    let p_tm = sub64(pos, dt);
                    let p_bp = add64(pos, db);
                    let p_bm = sub64(pos, db);
                    let pos_norms = [
                        pos_norm,
                        to_norm_pos(p_tp, bbox_center, inv_diag),
                        to_norm_pos(p_tm, bbox_center, inv_diag),
                        to_norm_pos(p_bp, bbox_center, inv_diag),
                        to_norm_pos(p_bm, bbox_center, inv_diag),
                    ];
                    let (mut sample, mut fd_heights) =
                        evaluate_preset_with_fd_heights(pos_norms, n_s, ao, curv, &ctx);
                    if td.decal_mask != 0 {
                        apply_decals_with_fd_heights(
                            &mut sample,
                            &mut ao,
                            &mut fd_heights,
                            [pos, p_tp, p_tm, p_bp, p_bm],
                            n_s,
                            prepared_decals,
                            td.decal_mask,
                        );
                    }
                    let [h_tp, h_tm, h_bp, h_bm] = fd_heights;
                    let dh_dt = (h_tp - h_tm) * inv_two_eps;
                    let dh_db = (h_bp - h_bm) * inv_two_eps;
                    let ts_n = normalize64([-dh_dt * bump_strength, -dh_db * bump_strength, 1.0])
                        .unwrap_or([0.0, 0.0, 1.0]);
                    (sample, ts_n)
                } else {
                    let mut sample = evaluate_preset(pos_norm, n_s, ao, curv, &ctx);
                    if td.decal_mask != 0 {
                        apply_decals(
                            &mut sample,
                            &mut ao,
                            pos,
                            n_s,
                            prepared_decals,
                            td.decal_mask,
                        );
                    }
                    (sample, [0.0, 0.0, 1.0])
                };

                let ao_u8 = float_to_u8(ao);
                let rough_u8 = float_to_u8(sample.roughness);
                let metal_u8 = float_to_u8(sample.metallic);

                albedo_slice[local_off] = float_to_u8(sample.albedo[0]);
                albedo_slice[local_off + 1] = float_to_u8(sample.albedo[1]);
                albedo_slice[local_off + 2] = float_to_u8(sample.albedo[2]);

                // glTF 2.0 metallicRoughnessTexture: R = occlusion, G = roughness, B = metallic.
                mr_slice[local_off] = ao_u8;
                mr_slice[local_off + 1] = rough_u8;
                mr_slice[local_off + 2] = metal_u8;

                norm_slice[local_off] = float_to_u8(ts_n[0] * 0.5 + 0.5);
                norm_slice[local_off + 1] = float_to_u8(ts_n[1] * 0.5 + 0.5);
                norm_slice[local_off + 2] = float_to_u8(ts_n[2] * 0.5 + 0.5);

                ao_slice[local_off] = ao_u8;
                ao_slice[local_off + 1] = ao_u8;
                ao_slice[local_off + 2] = ao_u8;

                row_ao += ao;
                row_rough += sample.roughness;
                row_metal += sample.metallic;
            }

            *row_sum_slot = [row_ao, row_rough, row_metal];
        }

        band_rasterized
    };

    let rasterized_texels: usize = if workers <= 1 || band_count <= 1 {
        let mut band_hits = vec![TexelHit::EMPTY; band_texels];
        process_band(
            0,
            &band_bins[0],
            &mut filled,
            &mut row_sums,
            &mut albedo_buf,
            &mut mr_buf,
            &mut norm_buf,
            &mut ao_buf,
            &mut band_hits,
        )
    } else {
        struct BandTask<'a> {
            y_start: usize,
            band_tris: &'a [u32],
            filled_slice: &'a mut [u8],
            sums_chunk: &'a mut [[f64; 3]],
            albedo_slice: &'a mut [u8],
            mr_slice: &'a mut [u8],
            norm_slice: &'a mut [u8],
            ao_slice: &'a mut [u8],
        }

        let mut tasks = Vec::with_capacity(band_count);
        let mut albedo_chunks = albedo_buf.chunks_mut(band_bytes);
        let mut mr_chunks = mr_buf.chunks_mut(band_bytes);
        let mut norm_chunks = norm_buf.chunks_mut(band_bytes);
        let mut ao_chunks = ao_buf.chunks_mut(band_bytes);
        let mut filled_chunks = filled.chunks_mut(band_texels);

        for (chunk_idx, (sums_chunk, band_tris)) in row_sums
            .chunks_mut(rows_per_band)
            .zip(band_bins.iter())
            .enumerate()
        {
            if let (
                Some(filled_slice),
                Some(albedo_slice),
                Some(mr_slice),
                Some(norm_slice),
                Some(ao_slice),
            ) = (
                filled_chunks.next(),
                albedo_chunks.next(),
                mr_chunks.next(),
                norm_chunks.next(),
                ao_chunks.next(),
            ) {
                tasks.push(BandTask {
                    y_start: chunk_idx * rows_per_band,
                    band_tris: band_tris.as_slice(),
                    filled_slice,
                    sums_chunk,
                    albedo_slice,
                    mr_slice,
                    norm_slice,
                    ao_slice,
                });
            }
        }
        tasks.reverse();
        let active_workers = workers.min(tasks.len()).max(1);
        let queue = std::sync::Mutex::new(tasks);
        let queue_ref = &queue;
        let process_band_ref = &process_band;

        let run_worker = || -> usize {
            let mut band_hits = vec![TexelHit::EMPTY; band_texels];
            let mut local_count = 0usize;
            loop {
                let next_task = queue_ref.lock().expect("band work queue poisoned").pop();
                let Some(task) = next_task else {
                    break;
                };
                local_count += process_band_ref(
                    task.y_start,
                    task.band_tris,
                    task.filled_slice,
                    task.sums_chunk,
                    task.albedo_slice,
                    task.mr_slice,
                    task.norm_slice,
                    task.ao_slice,
                    &mut band_hits,
                );
            }
            local_count
        };

        std::thread::scope(|scope| {
            let handles: Vec<_> = (1..active_workers)
                .map(|_| scope.spawn(run_worker))
                .collect();
            let mut total = run_worker();
            for h in handles {
                total += h.join().expect("synth worker panicked");
            }
            total
        })
    };

    if rasterized_texels == 0 {
        return Err(invalid(
            "material synthesis requires non-degenerate UV0 coverage",
        ));
    }

    let mut ao_sum = 0.0_f64;
    let mut roughness_sum = 0.0_f64;
    let mut metallic_sum = 0.0_f64;
    for [r_ao, r_rough, r_metal] in row_sums {
        ao_sum += r_ao;
        roughness_sum += r_rough;
        metallic_sum += r_metal;
    }

    dilate_four_maps(
        res,
        options.dilation_px,
        workers,
        &mut filled,
        [&mut albedo_buf, &mut mr_buf, &mut norm_buf, &mut ao_buf],
    );

    let (albedo_png, metallic_roughness_png, normal_png, ao_png) = if workers > 1 {
        let resolution = options.resolution;
        std::thread::scope(|scope| {
            let h_mr = scope.spawn(|| encode_rgb_png(resolution, &mr_buf));
            let h_norm = scope.spawn(|| encode_rgb_png(resolution, &norm_buf));
            let h_ao = scope.spawn(|| encode_rgb_png(resolution, &ao_buf));
            let albedo_res = encode_rgb_png(resolution, &albedo_buf);
            let mr_res = h_mr.join().expect("mr PNG encoder panicked");
            let norm_res = h_norm.join().expect("normal PNG encoder panicked");
            let ao_res = h_ao.join().expect("ao PNG encoder panicked");
            Ok::<_, ModelError>((albedo_res?, mr_res?, norm_res?, ao_res?))
        })?
    } else {
        (
            encode_rgb_png(options.resolution, &albedo_buf)?,
            encode_rgb_png(options.resolution, &mr_buf)?,
            encode_rgb_png(options.resolution, &norm_buf)?,
            encode_rgb_png(options.resolution, &ao_buf)?,
        )
    };

    let denom = rasterized_texels as f64;
    Ok(SynthesizedMaterialMaps {
        preset: options.preset,
        resolution: options.resolution,
        albedo_png,
        metallic_roughness_png,
        normal_png,
        ao_png,
        coverage: (denom / total_texels as f64) as f32,
        mean_ao: (ao_sum / denom) as f32,
        mean_roughness: (roughness_sum / denom) as f32,
        mean_metallic: (metallic_sum / denom) as f32,
        rasterized_texels,
    })
}

/// Attach synthesized PBR PNG maps to a glTF `Material` and insert all 4 PNG
/// buffers into `EmbeddedTextures` with unit factor multipliers.
pub fn apply_synthesized_maps_to_material(
    material: &mut crate::game::export::Material,
    name_prefix: &str,
    maps: &SynthesizedMaterialMaps,
    embedded: &mut crate::game::export::EmbeddedTextures,
) {
    let albedo_uri = format!("{name_prefix}_albedo.png");
    let mr_uri = format!("{name_prefix}_mr.png");
    let normal_uri = format!("{name_prefix}_normal.png");
    let ao_uri = format!("{name_prefix}_ao.png");

    material.base_color = [1.0, 1.0, 1.0, 1.0];
    material.metallic = 1.0;
    material.roughness = 1.0;
    material.normal_scale = Some(1.0);
    material.occlusion_strength = Some(1.0);
    material.base_color_texture = Some(crate::game::export::TextureReference {
        uri: albedo_uri.clone(),
        tex_coord: 0,
    });
    material.metallic_roughness_texture = Some(crate::game::export::TextureReference {
        uri: mr_uri.clone(),
        tex_coord: 0,
    });
    material.normal_texture = Some(crate::game::export::TextureReference {
        uri: normal_uri.clone(),
        tex_coord: 0,
    });
    material.occlusion_texture = Some(crate::game::export::TextureReference {
        uri: ao_uri.clone(),
        tex_coord: 0,
    });

    embedded.insert(albedo_uri, maps.albedo_png.clone());
    embedded.insert(mr_uri, maps.metallic_roughness_png.clone());
    embedded.insert(normal_uri, maps.normal_png.clone());
    embedded.insert(ao_uri, maps.ao_png.clone());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::export::{
        AssetBundle, EmbeddedTextures, Material, Options, glb_bundle, validate_embedded_textures,
    };
    use serde_json::{Value, json};

    const PNG_SIG: &[u8; 8] = b"\x89PNG\r\n\x1a\n";

    fn beveled_unwrapped_box() -> PolyMesh {
        let box_mesh = evaluate_reference(
            &crate::plan(
                &PolyMesh::default(),
                &Operation::Primitive(Primitive::Box {
                    size: [4.0, 3.0, 2.0],
                }),
            )
            .unwrap(),
        )
        .unwrap();
        let top = select_normal(&box_mesh, [0.0, 0.0, 1.0], 0.999).unwrap()[0];
        let inset = evaluate_reference(
            &crate::plan(
                &box_mesh,
                &Operation::Inset {
                    face: top,
                    distance: 0.4,
                },
            )
            .unwrap(),
        )
        .unwrap();
        let pocket = evaluate_reference(
            &crate::plan(
                &inset,
                &Operation::Extrude {
                    faces: vec![top],
                    offset: [0.0, 0.0, -0.8],
                },
            )
            .unwrap(),
        )
        .unwrap();
        let edge = *pocket
            .edges
            .iter()
            .find(|(_, e)| {
                e.vertices.iter().all(|v| {
                    (pocket.vertices[v][2] - (-1.0)).abs() < 1e-4
                        && (pocket.vertices[v][1] - (-1.5)).abs() < 1e-4
                })
            })
            .unwrap()
            .0;
        let mut beveled = evaluate_reference(
            &crate::plan(&pocket, &Operation::Bevel { edge, width: 0.2 }).unwrap(),
        )
        .unwrap();
        let faces: Vec<FaceId> = beveled.faces.keys().copied().collect();
        smart_unwrap_and_pack(&mut beveled, &faces, &SmartUvOptions::default()).unwrap();
        beveled
    }

    #[test]
    fn synthesize_all_six_presets_produce_valid_pngs_and_distinct_pbr_stats() {
        let mesh = beveled_unwrapped_box();
        let presets = [
            MaterialPreset::PaintedMetal,
            MaterialPreset::BrushedMetal,
            MaterialPreset::WeatheredStone,
            MaterialPreset::WoodGrain,
            MaterialPreset::Concrete,
            MaterialPreset::ScifiPanel,
        ];

        let mut results = Vec::with_capacity(presets.len());
        for preset in presets {
            let opts = MaterialSynthOptions {
                preset,
                resolution: 64,
                ..MaterialSynthOptions::default()
            };
            let maps = synthesize_pbr_material(&mesh, &opts).unwrap();
            let maps_again = synthesize_pbr_material(&mesh, &opts).unwrap();
            assert_eq!(
                maps, maps_again,
                "synthesis must be bit-exact deterministic for {preset:?}"
            );

            assert_eq!(maps.preset, preset);
            assert_eq!(maps.resolution, 64);
            assert!(maps.rasterized_texels > 0);
            assert!(
                maps.coverage > 0.2 && maps.coverage <= 1.0,
                "unexpected coverage for {preset:?}: {}",
                maps.coverage
            );
            assert!(maps.mean_ao > 0.1 && maps.mean_ao <= 1.0);
            assert!(maps.mean_roughness >= 0.04 && maps.mean_roughness <= 1.0);
            assert!(maps.mean_metallic >= 0.0 && maps.mean_metallic <= 1.0);

            for (label, png_bytes) in [
                ("albedo", &maps.albedo_png),
                ("metallic_roughness", &maps.metallic_roughness_png),
                ("normal", &maps.normal_png),
                ("ao", &maps.ao_png),
            ] {
                assert!(
                    png_bytes.starts_with(PNG_SIG),
                    "{preset:?} {label} PNG missing valid signature"
                );
            }
            results.push(maps);
        }

        let brushed = &results[1];
        let stone = &results[2];
        assert!(
            brushed.mean_metallic > stone.mean_metallic + 0.5,
            "expected BrushedMetal ({}) to be significantly more metallic than WeatheredStone ({})",
            brushed.mean_metallic,
            stone.mean_metallic
        );
    }

    #[test]
    fn synthesized_material_embeds_four_pbr_textures_in_valid_glb_bundle() {
        let mesh = beveled_unwrapped_box();
        let opts = MaterialSynthOptions {
            preset: MaterialPreset::PaintedMetal,
            resolution: 64,
            ..MaterialSynthOptions::default()
        };
        let maps = synthesize_pbr_material(&mesh, &opts).unwrap();

        let mut material = Material {
            name: Some("painted_box".into()),
            ..Default::default()
        };
        let mut embedded = EmbeddedTextures::new();
        apply_synthesized_maps_to_material(&mut material, "painted_box", &maps, &mut embedded);
        assert_eq!(embedded.len(), 4);

        let mut export_options = Options::default();
        export_options.materials.insert(0, material);
        validate_embedded_textures(&mesh, &export_options, &embedded).unwrap();

        let bundle = AssetBundle {
            asset_name: "painted_box",
            lod0: &mesh,
            lods: &[],
            colliders: &[],
        };
        let glb = glb_bundle(&bundle, &export_options, &embedded).unwrap();
        let check = crate::export_checks::check_glb_bytes(&glb).unwrap();
        assert_eq!(check["ok"], json!(true), "{check}");

        let json_len = u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize;
        let doc: Value = serde_json::from_slice(&glb[20..20 + json_len]).unwrap();
        assert_eq!(
            doc["images"].as_array().map(Vec::len),
            Some(4),
            "expected 4 distinct embedded PBR images in GLB"
        );
        let mat0 = &doc["materials"][0];
        assert!(mat0["pbrMetallicRoughness"]["baseColorTexture"]["index"].is_number());
        assert!(mat0["pbrMetallicRoughness"]["metallicRoughnessTexture"]["index"].is_number());
        assert!(mat0["normalTexture"]["index"].is_number());
        assert!(mat0["occlusionTexture"]["index"].is_number());
    }

    #[test]
    fn synthesize_multicore_matches_single_threaded_bit_exact() {
        let mesh = beveled_unwrapped_box();
        let opts = MaterialSynthOptions {
            preset: MaterialPreset::ScifiPanel,
            resolution: 64,
            ao_samples: 8,
            ..MaterialSynthOptions::default()
        };
        let single = synthesize_pbr_material_with_workers(&mesh, &opts, 1).unwrap();
        let multi = synthesize_pbr_material_with_workers(&mesh, &opts, 4).unwrap();
        assert_eq!(
            single, multi,
            "material synthesis must be bit-exact independent of worker count"
        );
    }

    #[test]
    fn synthesize_top_coat_layers_modify_pbr_and_preserve_none_bit_exact() {
        let mesh = beveled_unwrapped_box();
        let base_opts = MaterialSynthOptions {
            preset: MaterialPreset::PaintedMetal,
            resolution: 64,
            ao_samples: 8,
            ..MaterialSynthOptions::default()
        };
        let base_maps = synthesize_pbr_material(&mesh, &base_opts).unwrap();

        // top_coat: None must stay 100% bit-exact regardless of amount/threshold.
        let none_maps = synthesize_pbr_material(
            &mesh,
            &MaterialSynthOptions {
                top_coat: None,
                top_coat_amount: 0.95,
                top_coat_threshold: -0.25,
                ..base_opts.clone()
            },
        )
        .unwrap();
        assert_eq!(
            none_maps, base_maps,
            "top_coat: None must preserve bit-exact output"
        );

        // top_coat_amount == 0.0 must also skip top-coat logic bit-exactly.
        let zero_amount_maps = synthesize_pbr_material(
            &mesh,
            &MaterialSynthOptions {
                top_coat: Some(TopCoatKind::Snow),
                top_coat_amount: 0.0,
                top_coat_threshold: -0.5,
                ..base_opts.clone()
            },
        )
        .unwrap();
        assert_eq!(
            zero_amount_maps, base_maps,
            "top_coat_amount == 0.0 must preserve bit-exact output"
        );

        // Backward-compatible JSON deserialization defaults and snake_case TopCoatKind parsing.
        let legacy: MaterialSynthOptions =
            serde_json::from_value(json!({ "preset": "painted_metal" })).unwrap();
        assert_eq!(legacy.top_coat, None);
        assert!((legacy.top_coat_amount - 0.5).abs() < 1e-6);
        assert!((legacy.top_coat_threshold - 0.45).abs() < 1e-6);
        let rust_opt: MaterialSynthOptions =
            serde_json::from_value(json!({ "top_coat": "rust_streaks" })).unwrap();
        assert_eq!(rust_opt.top_coat, Some(TopCoatKind::RustStreaks));

        // Validation rejects out-of-range and non-finite top_coat parameters.
        for bad_opts in [
            MaterialSynthOptions {
                top_coat_amount: -0.01,
                ..base_opts.clone()
            },
            MaterialSynthOptions {
                top_coat_amount: 1.01,
                ..base_opts.clone()
            },
            MaterialSynthOptions {
                top_coat_amount: f32::NAN,
                ..base_opts.clone()
            },
            MaterialSynthOptions {
                top_coat_threshold: -1.01,
                ..base_opts.clone()
            },
            MaterialSynthOptions {
                top_coat_threshold: 1.01,
                ..base_opts.clone()
            },
            MaterialSynthOptions {
                top_coat_threshold: f32::INFINITY,
                ..base_opts.clone()
            },
        ] {
            assert!(
                synthesize_pbr_material(&mesh, &bad_opts).is_err(),
                "expected invalid top_coat options to fail: {bad_opts:?}"
            );
        }

        let coats = [
            TopCoatKind::Snow,
            TopCoatKind::Moss,
            TopCoatKind::Dust,
            TopCoatKind::RustStreaks,
        ];
        let mut coat_maps = Vec::with_capacity(coats.len());
        for coat in coats {
            let opts = MaterialSynthOptions {
                top_coat: Some(coat),
                top_coat_amount: 0.85,
                top_coat_threshold: 0.35,
                ..base_opts.clone()
            };
            let maps = synthesize_pbr_material(&mesh, &opts).unwrap();
            let maps_again = synthesize_pbr_material(&mesh, &opts).unwrap();
            assert_eq!(
                maps, maps_again,
                "top coat {coat:?} synthesis must be bit-exact deterministic"
            );

            for (label, png_bytes) in [
                ("albedo", &maps.albedo_png),
                ("metallic_roughness", &maps.metallic_roughness_png),
                ("normal", &maps.normal_png),
                ("ao", &maps.ao_png),
            ] {
                assert!(
                    png_bytes.starts_with(PNG_SIG),
                    "{coat:?} {label} PNG missing valid signature"
                );
            }

            assert_ne!(
                maps.albedo_png, base_maps.albedo_png,
                "{coat:?} must modify albedo map"
            );
            assert_ne!(
                maps.metallic_roughness_png, base_maps.metallic_roughness_png,
                "{coat:?} must modify metallic-roughness map"
            );
            assert_ne!(
                maps.normal_png, base_maps.normal_png,
                "{coat:?} must modify detail normal map via height delta"
            );
            assert_eq!(
                maps.ao_png, base_maps.ao_png,
                "{coat:?} must keep geometric AO map unchanged"
            );
            assert!(
                maps.mean_metallic < base_maps.mean_metallic,
                "{coat:?} must lower PaintedMetal mean_metallic ({} vs {})",
                maps.mean_metallic,
                base_maps.mean_metallic
            );
            assert!(
                maps.mean_roughness > base_maps.mean_roughness,
                "{coat:?} must raise PaintedMetal mean_roughness ({} vs {})",
                maps.mean_roughness,
                base_maps.mean_roughness
            );
            coat_maps.push((coat, maps));
        }

        for i in 0..coat_maps.len() {
            for j in (i + 1)..coat_maps.len() {
                assert_ne!(
                    coat_maps[i].1.albedo_png, coat_maps[j].1.albedo_png,
                    "top coats {:?} and {:?} must produce distinct albedo maps",
                    coat_maps[i].0, coat_maps[j].0
                );
            }
        }
    }

    fn decode_rgb_png(bytes: &[u8]) -> Vec<u8> {
        let decoder = png::Decoder::new(std::io::Cursor::new(bytes));
        let mut reader = decoder.read_info().unwrap();
        let mut buf = vec![0u8; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut buf).unwrap();
        buf.truncate(info.buffer_size());
        buf
    }

    fn count_changed_rgb_pixels(a: &[u8], b: &[u8], min_channel_delta: u8) -> usize {
        assert_eq!(a.len(), b.len());
        a.as_chunks::<3>()
            .0
            .iter()
            .zip(b.as_chunks::<3>().0.iter())
            .filter(|(pa, pb)| {
                pa[0].abs_diff(pb[0]) >= min_channel_delta
                    || pa[1].abs_diff(pb[1]) >= min_channel_delta
                    || pa[2].abs_diff(pb[2]) >= min_channel_delta
            })
            .count()
    }

    #[test]
    fn synthesize_projected_decals_stamp_all_seven_kinds_and_preserve_empty_bit_exact() {
        let mesh = beveled_unwrapped_box();
        let base_opts = MaterialSynthOptions {
            preset: MaterialPreset::PaintedMetal,
            resolution: 128,
            ao_samples: 8,
            ..MaterialSynthOptions::default()
        };
        let base_maps = synthesize_pbr_material(&mesh, &base_opts).unwrap();

        // Empty decals list must preserve 100% bit-exact output.
        let empty_opts = MaterialSynthOptions {
            decals: Vec::new(),
            ..base_opts.clone()
        };
        let empty_maps = synthesize_pbr_material(&mesh, &empty_opts).unwrap();
        assert_eq!(
            empty_maps, base_maps,
            "decals: vec![] must preserve bit-exact output"
        );

        // Serde compatibility: empty decals omitted and defaults preserved.
        let serialized = serde_json::to_value(&empty_opts).unwrap();
        assert!(serialized.get("decals").is_none());
        let parsed_decal: DecalSpec = serde_json::from_value(json!({
            "kind": "warning_stripe",
            "position": [0.0, 1.5, 0.0],
            "normal": [0.0, 1.0, 0.0]
        }))
        .unwrap();
        assert_eq!(parsed_decal.kind, DecalKind::WarningStripe);
        assert!((parsed_decal.radius - 0.25).abs() < 1e-6);
        assert!((parsed_decal.depth - 0.5).abs() < 1e-6);
        assert!((parsed_decal.opacity - 1.0).abs() < 1e-6);

        // Validation rejects > 32 decals and invalid fields.
        let too_many = MaterialSynthOptions {
            decals: vec![DecalSpec::default(); 33],
            ..base_opts.clone()
        };
        assert!(synthesize_pbr_material(&mesh, &too_many).is_err());
        for bad_decal in [
            DecalSpec {
                normal: [0.0, 0.0, 0.0],
                ..DecalSpec::default()
            },
            DecalSpec {
                position: [f32::NAN, 0.0, 0.0],
                ..DecalSpec::default()
            },
            DecalSpec {
                radius: 0.0,
                ..DecalSpec::default()
            },
            DecalSpec {
                radius: 1.5e4,
                ..DecalSpec::default()
            },
            DecalSpec {
                depth: 1.5,
                ..DecalSpec::default()
            },
            DecalSpec {
                opacity: -0.1,
                ..DecalSpec::default()
            },
            DecalSpec {
                color: Some([1.2, 0.0, 0.0]),
                ..DecalSpec::default()
            },
            DecalSpec {
                metallic: Some(1.1),
                ..DecalSpec::default()
            },
            DecalSpec {
                roughness: Some(-0.05),
                ..DecalSpec::default()
            },
        ] {
            let bad_opts = MaterialSynthOptions {
                decals: vec![bad_decal],
                ..base_opts.clone()
            };
            assert!(
                synthesize_pbr_material(&mesh, &bad_opts).is_err(),
                "expected invalid decal options to fail"
            );
        }

        // Stamp all 7 DecalKinds onto distinct flat regions of the beveled box.
        let all_seven_decals = vec![
            DecalSpec {
                kind: DecalKind::BoltRing,
                position: [2.0, 0.0, 0.0],
                normal: [1.0, 0.0, 0.0],
                radius: 0.45,
                rotation_deg: 0.0,
                depth: 0.65,
                opacity: 1.0,
                color: None,
                metallic: None,
                roughness: None,
            },
            DecalSpec {
                kind: DecalKind::VentGrille,
                position: [-2.0, 0.0, 0.0],
                normal: [-1.0, 0.0, 0.0],
                radius: 0.45,
                rotation_deg: 0.0,
                depth: 0.65,
                opacity: 1.0,
                color: None,
                metallic: None,
                roughness: None,
            },
            DecalSpec {
                kind: DecalKind::WarningStripe,
                position: [-0.95, 1.5, 0.0],
                normal: [0.0, 1.0, 0.0],
                radius: 0.48,
                rotation_deg: 0.0,
                depth: 0.5,
                opacity: 1.0,
                color: None,
                metallic: None,
                roughness: None,
            },
            DecalSpec {
                kind: DecalKind::CrackImpact,
                position: [0.95, 1.5, 0.0],
                normal: [0.0, 1.0, 0.0],
                radius: 0.48,
                rotation_deg: 20.0,
                depth: 0.75,
                opacity: 1.0,
                color: None,
                metallic: None,
                roughness: None,
            },
            DecalSpec {
                kind: DecalKind::ScorchMark,
                position: [0.0, -1.5, 0.2],
                normal: [0.0, -1.0, 0.0],
                radius: 0.48,
                rotation_deg: 0.0,
                depth: 0.6,
                opacity: 1.0,
                color: None,
                metallic: None,
                roughness: None,
            },
            DecalSpec {
                kind: DecalKind::CarvedRune,
                position: [0.0, 0.2, -1.0],
                normal: [0.0, 0.0, -1.0],
                radius: 0.52,
                rotation_deg: 0.0,
                depth: 0.75,
                opacity: 1.0,
                color: Some([0.92, 0.72, 0.18]),
                metallic: None,
                roughness: None,
            },
            DecalSpec {
                kind: DecalKind::PanelSeam,
                position: [0.0, 0.0, 0.2],
                normal: [0.0, 0.0, 1.0],
                radius: 0.55,
                rotation_deg: 15.0,
                depth: 0.65,
                opacity: 1.0,
                color: None,
                metallic: None,
                roughness: None,
            },
        ];

        let decaled_opts = MaterialSynthOptions {
            decals: all_seven_decals.clone(),
            ..base_opts.clone()
        };
        let decaled_maps = synthesize_pbr_material(&mesh, &decaled_opts).unwrap();
        let decaled_again = synthesize_pbr_material(&mesh, &decaled_opts).unwrap();
        assert_eq!(
            decaled_maps, decaled_again,
            "projected decal synthesis must be bit-exact deterministic"
        );
        let decaled_single = synthesize_pbr_material_with_workers(&mesh, &decaled_opts, 1).unwrap();
        assert_eq!(
            decaled_maps, decaled_single,
            "projected decal synthesis must match single-threaded output bit-exact"
        );

        for (label, png_bytes) in [
            ("albedo", &decaled_maps.albedo_png),
            ("metallic_roughness", &decaled_maps.metallic_roughness_png),
            ("normal", &decaled_maps.normal_png),
            ("ao", &decaled_maps.ao_png),
        ] {
            assert!(
                png_bytes.starts_with(PNG_SIG),
                "decaled {label} PNG missing valid signature"
            );
        }

        let base_albedo_px = decode_rgb_png(&base_maps.albedo_png);
        let decaled_albedo_px = decode_rgb_png(&decaled_maps.albedo_png);
        let base_normal_px = decode_rgb_png(&base_maps.normal_png);
        let decaled_normal_px = decode_rgb_png(&decaled_maps.normal_png);
        let base_ao_px = decode_rgb_png(&base_maps.ao_png);
        let decaled_ao_px = decode_rgb_png(&decaled_maps.ao_png);

        let albedo_delta = count_changed_rgb_pixels(&base_albedo_px, &decaled_albedo_px, 8);
        let normal_delta = count_changed_rgb_pixels(&base_normal_px, &decaled_normal_px, 8);
        let ao_delta = count_changed_rgb_pixels(&base_ao_px, &decaled_ao_px, 8);
        assert!(
            albedo_delta > 200,
            "expected visible albedo pixel delta from 7 decals (got {albedo_delta})"
        );
        assert!(
            normal_delta > 200,
            "expected visible normal map relief delta from 7 decals (got {normal_delta})"
        );
        assert!(
            ao_delta > 100,
            "expected visible AO cavity delta from 7 decals (got {ao_delta})"
        );

        // Verify each individual DecalKind stamps visible albedo and normal deltas on its own.
        let quick_base_opts = MaterialSynthOptions {
            resolution: 96,
            ao_samples: 4,
            ..base_opts
        };
        let quick_base = synthesize_pbr_material(&mesh, &quick_base_opts).unwrap();
        let quick_base_albedo = decode_rgb_png(&quick_base.albedo_png);
        let quick_base_normal = decode_rgb_png(&quick_base.normal_png);
        for spec in &all_seven_decals {
            let one_maps = synthesize_pbr_material(
                &mesh,
                &MaterialSynthOptions {
                    decals: vec![spec.clone()],
                    ..quick_base_opts.clone()
                },
            )
            .unwrap();
            let a_diff = count_changed_rgb_pixels(
                &quick_base_albedo,
                &decode_rgb_png(&one_maps.albedo_png),
                6,
            );
            let n_diff = count_changed_rgb_pixels(
                &quick_base_normal,
                &decode_rgb_png(&one_maps.normal_png),
                6,
            );
            assert!(
                a_diff > 10 && n_diff > 10,
                "decal {:?} must stamp visible albedo ({a_diff}) and normal ({n_diff}) deltas",
                spec.kind
            );
        }

        // Embed all 4 synthesized PNGs into a valid GLB bundle and validate via export_checks.
        let mut material = Material {
            name: Some("decaled_box".into()),
            ..Default::default()
        };
        let mut embedded = EmbeddedTextures::new();
        apply_synthesized_maps_to_material(
            &mut material,
            "decaled_box",
            &decaled_maps,
            &mut embedded,
        );
        assert_eq!(embedded.len(), 4);

        let mut export_options = Options::default();
        export_options.materials.insert(0, material);
        validate_embedded_textures(&mesh, &export_options, &embedded).unwrap();

        let bundle = AssetBundle {
            asset_name: "decaled_box",
            lod0: &mesh,
            lods: &[],
            colliders: &[],
        };
        let glb = glb_bundle(&bundle, &export_options, &embedded).unwrap();
        let check = crate::export_checks::check_glb_bytes(&glb).unwrap();
        assert_eq!(check["ok"], json!(true), "{check}");
    }
}
