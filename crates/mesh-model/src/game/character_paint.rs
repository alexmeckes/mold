//! Multi-zone 3D-space and `$role`-driven procedural PBR character painter.
//!
//! Synthesizes deterministic, seamless glTF 2.0 PBR texture sets (`albedo`,
//! `metallic-roughness`, OpenGL tangent-space `normal`, and `ao`) into UV0 space
//! in a single draw-call [`Material`] + [`EmbeddedTextures`] bundle.

use super::export::{EmbeddedTextures, Material, TextureReference};
use super::*;

// ============================================================================
// 1. Public Specification & Result Types
// ============================================================================

/// Built-in multi-zone character painting presets.
#[derive(
    Clone,
    Copy,
    Debug,
    Default,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Serialize,
    Deserialize,
    schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum CharacterPaintPreset {
    #[default]
    FrontierRanger,
    ArmoredKnight,
    StylizedHero,
    TimberWolf,
    Custom,
}

/// Procedural 3D-space material shader assigned to a character zone.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum CharacterZoneMaterial {
    /// Organic skin with subtle subsurface cheek/knuckle tonal warmth and fine pore bump.
    Skin {
        tone: [f32; 3],
        warmth: f32,
        roughness: f32,
    },
    /// Crisscross linen/canvas thread weave across albedo, AO, roughness, and normal.
    WovenCloth {
        color: [f32; 3],
        weave_scale: f32,
        roughness: f32,
    },
    /// Pebbled grain leather with burnished edge wear and horizontal seam stitches.
    StitchedLeather {
        color: [f32; 3],
        stitch_color: [f32; 3],
        roughness: f32,
    },
    /// Anisotropic brushed steel/brass with curvature-driven edge wear and crevice patina.
    ForgedMetal {
        color: [f32; 3],
        metallic: f32,
        roughness: f32,
        wear: f32,
    },
    /// Directional 3D dorsal-saddle / ventral-belly fur coat with anisotropic strand relief.
    FurCoat {
        primary_color: [f32; 3],
        belly_color: [f32; 3],
        accent_color: [f32; 3],
        strand_scale: f32,
    },
    /// General-purpose configurable procedural PBR material.
    CustomPbr {
        albedo: [f32; 3],
        metallic: f32,
        roughness: f32,
        noise_strength: f32,
    },
}

/// Spatial or topological target mask for a [`CharacterZoneRule`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CharacterZoneTarget {
    /// Explicit face IDs (e.g. from `$head`, `$torso`, `$hand_l`, `$foot_l` role lists).
    Faces(Vec<FaceId>),
    /// Normalized `[0.0, 1.0]` vertical height band along the mesh Z bounds.
    HeightBand {
        z_min_frac: f32,
        z_max_frac: f32,
        blend_width: f32,
    },
    /// Entire character surface.
    All,
}

/// Ordered zone painting rule layered onto the character PBR maps.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CharacterZoneRule {
    pub name: String,
    pub target: CharacterZoneTarget,
    pub material: CharacterZoneMaterial,
}

/// Procedural facial feature overlay painted on the `+Y` front face of the head.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct FacialPaintSpec {
    pub enabled: bool,
    pub iris_color: [f32; 3],
    pub brow_color: [f32; 3],
    pub lip_color: [f32; 3],
    /// Normalized height fraction `[0.0, 1.0]` for the eye line (default `0.922`).
    pub eye_z_frac: f32,
    /// Half horizontal spacing between eye centers as a fraction of character height (default `0.028`).
    pub eye_half_spacing_frac: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub war_paint_color: Option<[f32; 3]>,
}

impl Default for FacialPaintSpec {
    fn default() -> Self {
        Self {
            enabled: true,
            iris_color: [0.22, 0.44, 0.30],
            brow_color: [0.18, 0.12, 0.08],
            lip_color: [0.64, 0.36, 0.33],
            eye_z_frac: 0.922,
            eye_half_spacing_frac: 0.028,
            war_paint_color: None,
        }
    }
}

/// Procedural leather waist belt and metallic front buckle overlay.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct BeltPaintSpec {
    pub enabled: bool,
    /// Normalized height fraction `[0.0, 1.0]` of the belt centerline (default `0.53`).
    pub z_frac: f32,
    /// Half vertical belt thickness as a fraction of character height (default `0.025`).
    pub half_width_frac: f32,
    pub leather_color: [f32; 3],
    pub buckle_color: [f32; 3],
}

impl Default for BeltPaintSpec {
    fn default() -> Self {
        Self {
            enabled: true,
            z_frac: 0.53,
            half_width_frac: 0.025,
            leather_color: [0.24, 0.14, 0.08],
            buckle_color: [0.82, 0.65, 0.24],
        }
    }
}

/// Full configuration for [`synthesize_character_pbr`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct CharacterPaintSpec {
    pub preset: CharacterPaintPreset,
    pub material_name: String,
    /// Square texture resolution (default `256`, clamped to `32..=1024`).
    pub resolution: u32,
    pub seed: u64,
    /// Tangent-space micro-bump strength (default `0.18`).
    pub bump_strength: f32,
    /// Custom zone overrides/layers applied in order on top of preset defaults.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub zones: Vec<CharacterZoneRule>,
    /// Optional facial feature specification; `None` uses the preset's default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub facial_paint: Option<FacialPaintSpec>,
    /// Optional belt specification; `None` uses the preset's default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub belt: Option<BeltPaintSpec>,
    /// Optional semantic anatomical role face lists (keys with or without leading `$`).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub role_faces: BTreeMap<String, Vec<FaceId>>,
}

impl Default for CharacterPaintSpec {
    fn default() -> Self {
        Self {
            preset: CharacterPaintPreset::FrontierRanger,
            material_name: "character_pbr".into(),
            resolution: 256,
            seed: 42,
            bump_strength: 0.18,
            zones: Vec::new(),
            facial_paint: None,
            belt: None,
            role_faces: BTreeMap::new(),
        }
    }
}

/// Synthesized character PBR material, embedded PNG maps, and coverage statistics.
#[derive(Clone, Debug, PartialEq)]
pub struct CharacterPaintResult {
    pub material: Material,
    pub embedded_textures: EmbeddedTextures,
    pub resolution: u32,
    pub coverage_ratio: f32,
    pub zones_painted: usize,
    pub facial_features_painted: bool,
    pub mean_roughness: f32,
    pub mean_metallic: f32,
    pub mean_ao: f32,
}

// ============================================================================
// 2. Deterministic Math & 3D Procedural Noise Primitives
// ============================================================================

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
fn seed64_to_u32(seed: u64) -> u32 {
    mix_hash((seed as u32) ^ ((seed >> 32) as u32).wrapping_mul(0x9E37_79B9))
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

    let nx00 = lerp(dot_grad(g[0], fx, fy, fz), dot_grad(g[1], fx1, fy, fz), u);
    let nx10 = lerp(dot_grad(g[2], fx, fy1, fz), dot_grad(g[3], fx1, fy1, fz), u);
    let nx01 = lerp(dot_grad(g[4], fx, fy, fz1), dot_grad(g[5], fx1, fy, fz1), u);
    let nx11 = lerp(
        dot_grad(g[6], fx, fy1, fz1),
        dot_grad(g[7], fx1, fy1, fz1),
        u,
    );

    let raw = lerp(lerp(nx00, nx10, v), lerp(nx01, nx11, v), w);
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

/// Batched 4-point 3D gradient noise sharing corner gradient hashes across points in the same cell.
#[inline]
fn noise3_4(pts: &[[f64; 3]; 4], seed: u32) -> [f64; 4] {
    let x0 = pts[0][0].floor() as i32;
    let y0 = pts[0][1].floor() as i32;
    let z0 = pts[0][2].floor() as i32;
    let grads = noise3_cell_grads(x0, y0, z0, seed);
    let mut out = [0.0_f64; 4];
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

#[inline]
fn scale4(pts: [[f64; 3]; 4], s: f64) -> [[f64; 3]; 4] {
    [
        scale64(pts[0], s),
        scale64(pts[1], s),
        scale64(pts[2], s),
        scale64(pts[3], s),
    ]
}

#[inline]
fn fbm3_2(p: [f64; 3], seed: u32) -> f64 {
    let n0 = noise3(p, seed);
    let n1 = noise3(scale64(p, 2.07), seed.wrapping_add(0x9E37_79B9));
    (n0 * 0.666_666_666_7 + n1 * 0.333_333_333_3).clamp(0.0, 1.0)
}

#[inline]
fn fbm3_2_5(pts: &[[f64; 3]; 5], seed: u32) -> [f64; 5] {
    let n0 = noise3_5(pts, seed);
    let n1 = noise3_5(&scale5(*pts, 2.07), seed.wrapping_add(0x9E37_79B9));
    std::array::from_fn(|i| (n0[i] * 0.666_666_666_7 + n1[i] * 0.333_333_333_3).clamp(0.0, 1.0))
}

#[inline]
fn fbm3_2_4(pts: &[[f64; 3]; 4], seed: u32) -> [f64; 4] {
    let n0 = noise3_4(pts, seed);
    let n1 = noise3_4(&scale4(*pts, 2.07), seed.wrapping_add(0x9E37_79B9));
    std::array::from_fn(|i| (n0[i] * 0.666_666_666_7 + n1[i] * 0.333_333_333_3).clamp(0.0, 1.0))
}

#[inline]
fn sd_rounded_box(u: f64, v: f64, bx: f64, by: f64, r: f64) -> f64 {
    let qx = u.abs() - (bx - r);
    let qy = v.abs() - (by - r);
    qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r
}

#[inline]
fn worker_count() -> usize {
    std::thread::available_parallelism()
        .map(usize::from)
        .unwrap_or(1)
        .clamp(1, 16)
}

// ============================================================================
// 3. Internal Prepared Rules, Geometry Analysis & PBR Samples
// ============================================================================

#[derive(Clone, Copy)]
struct PbrSample {
    albedo: [f64; 3],
    roughness: f64,
    metallic: f64,
    ao_mul: f64,
    height: f64,
}

impl PbrSample {
    #[inline]
    fn lerp(self, other: Self, t: f64) -> Self {
        let t = t.clamp(0.0, 1.0);
        Self {
            albedo: lerp_rgb(self.albedo, other.albedo, t),
            roughness: lerp(self.roughness, other.roughness, t).clamp(0.04, 1.0),
            metallic: lerp(self.metallic, other.metallic, t).clamp(0.0, 1.0),
            ao_mul: lerp(self.ao_mul, other.ao_mul, t).clamp(0.1, 1.0),
            height: lerp(self.height, other.height, t),
        }
    }
}

#[derive(Clone)]
enum PreparedTarget {
    All,
    HeightBand {
        z_min: f64,
        z_max: f64,
        blend: f64,
    },
    Faces(BTreeSet<FaceId>),
    /// Role faces intersected with a smooth vertical band (used for forearm bracers / tall boots).
    FacesAndHeight {
        faces: BTreeSet<FaceId>,
        z_min: f64,
        z_max: f64,
        blend: f64,
    },
}

#[derive(Clone)]
struct PreparedZone {
    target: PreparedTarget,
    material: CharacterZoneMaterial,
}

#[derive(Clone, Copy)]
struct CharacterBounds {
    min: [f64; 3],
    max: [f64; 3],
    center: [f64; 3],
    height: f64,
    inv_height: f64,
    span_y: f64,
    head_center_x: f64,
    head_center_y: f64,
    head_z_min_frac: f64,
    head_z_max_frac: f64,
    has_head_role: bool,
    wolf_eye_z: f64,
    wolf_eye_y_min: f64,
    wolf_eye_x: f64,
}

#[derive(Clone, Copy)]
struct PreparedFaceOverlay {
    enabled: bool,
    is_wolf: bool,
    iris_color: [f64; 3],
    brow_color: [f64; 3],
    lip_color: [f64; 3],
    eye_z_frac: f64,
    eye_half_spacing_frac: f64,
    war_paint_color: Option<[f64; 3]>,
}

#[derive(Clone, Copy)]
struct PreparedBeltOverlay {
    enabled: bool,
    z_frac: f64,
    half_width_frac: f64,
    leather_color: [f64; 3],
    buckle_color: [f64; 3],
}

#[derive(Clone, Copy)]
struct PaintTriData {
    p0: [f64; 3],
    p1: [f64; 3],
    p2: [f64; 3],
    n_g: [f64; 3],
    ns0: [f64; 3],
    ns1: [f64; 3],
    ns2: [f64; 3],
    c: [f64; 3],
    tri_t: [f64; 3],
    tri_sign: f64,
    /// Bitmask of face-targeted zones matching this triangle's FaceId (for up to 64 rules).
    face_zone_mask: u64,
    /// Bitmask of all zones (first 64) that can possibly have non-zero weight on this triangle.
    active_zone_mask: u64,
    /// Index into overflow rule list if there are > 64 rules; `u32::MAX` when unused.
    overflow_start: u32,
    overflow_len: u16,
    /// When `zones.len() <= 64` and no height-band zone is active on this triangle, holds the
    /// single winning opaque zone index; `u16::MAX` otherwise.
    single_opaque_zone: u16,
    /// Flags: bit 0 = is_head_role, bit 1 = is_arm_or_hand_role.
    role_flags: u8,
    /// Conservative per-triangle overlay flags (`OVL_BELT_POSSIBLE`, `OVL_FACE_POSSIBLE`).
    overlay_flags: u8,
}

const ROLE_FLAG_HEAD: u8 = 1 << 0;
const ROLE_FLAG_ARM_OR_HAND: u8 = 1 << 1;
const OVL_BELT_POSSIBLE: u8 = 1 << 0;
const OVL_FACE_POSSIBLE: u8 = 1 << 1;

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

// ============================================================================
// 4. Validation & Role Helpers
// ============================================================================

fn validate_rgb(c: [f32; 3], label: &str) -> Result<(), ModelError> {
    if c.iter().any(|v| !v.is_finite() || !(0.0..=1.0).contains(v)) {
        return Err(invalid(format!(
            "character_paint {label} channels must be finite in 0.0..=1.0"
        )));
    }
    Ok(())
}

fn validate_unit_f32(v: f32, label: &str) -> Result<(), ModelError> {
    if !v.is_finite() || !(0.0..=1.0).contains(&v) {
        return Err(invalid(format!(
            "character_paint {label} must be finite in 0.0..=1.0"
        )));
    }
    Ok(())
}

fn validate_zone_material(mat: &CharacterZoneMaterial, idx: usize) -> Result<(), ModelError> {
    match mat {
        CharacterZoneMaterial::Skin {
            tone,
            warmth,
            roughness,
        } => {
            validate_rgb(*tone, &format!("zones[{idx}].skin.tone"))?;
            validate_unit_f32(*warmth, &format!("zones[{idx}].skin.warmth"))?;
            validate_unit_f32(*roughness, &format!("zones[{idx}].skin.roughness"))?;
        }
        CharacterZoneMaterial::WovenCloth {
            color,
            weave_scale,
            roughness,
        } => {
            validate_rgb(*color, &format!("zones[{idx}].woven_cloth.color"))?;
            if !weave_scale.is_finite() || *weave_scale <= 0.0 || *weave_scale > 512.0 {
                return Err(invalid(format!(
                    "character_paint zones[{idx}].woven_cloth.weave_scale must be finite in (0.0, 512.0]"
                )));
            }
            validate_unit_f32(*roughness, &format!("zones[{idx}].woven_cloth.roughness"))?;
        }
        CharacterZoneMaterial::StitchedLeather {
            color,
            stitch_color,
            roughness,
        } => {
            validate_rgb(*color, &format!("zones[{idx}].stitched_leather.color"))?;
            validate_rgb(
                *stitch_color,
                &format!("zones[{idx}].stitched_leather.stitch_color"),
            )?;
            validate_unit_f32(
                *roughness,
                &format!("zones[{idx}].stitched_leather.roughness"),
            )?;
        }
        CharacterZoneMaterial::ForgedMetal {
            color,
            metallic,
            roughness,
            wear,
        } => {
            validate_rgb(*color, &format!("zones[{idx}].forged_metal.color"))?;
            validate_unit_f32(*metallic, &format!("zones[{idx}].forged_metal.metallic"))?;
            validate_unit_f32(*roughness, &format!("zones[{idx}].forged_metal.roughness"))?;
            validate_unit_f32(*wear, &format!("zones[{idx}].forged_metal.wear"))?;
        }
        CharacterZoneMaterial::FurCoat {
            primary_color,
            belly_color,
            accent_color,
            strand_scale,
        } => {
            validate_rgb(
                *primary_color,
                &format!("zones[{idx}].fur_coat.primary_color"),
            )?;
            validate_rgb(*belly_color, &format!("zones[{idx}].fur_coat.belly_color"))?;
            validate_rgb(
                *accent_color,
                &format!("zones[{idx}].fur_coat.accent_color"),
            )?;
            if !strand_scale.is_finite() || *strand_scale <= 0.0 || *strand_scale > 512.0 {
                return Err(invalid(format!(
                    "character_paint zones[{idx}].fur_coat.strand_scale must be finite in (0.0, 512.0]"
                )));
            }
        }
        CharacterZoneMaterial::CustomPbr {
            albedo,
            metallic,
            roughness,
            noise_strength,
        } => {
            validate_rgb(*albedo, &format!("zones[{idx}].custom_pbr.albedo"))?;
            validate_unit_f32(*metallic, &format!("zones[{idx}].custom_pbr.metallic"))?;
            validate_unit_f32(*roughness, &format!("zones[{idx}].custom_pbr.roughness"))?;
            validate_unit_f32(
                *noise_strength,
                &format!("zones[{idx}].custom_pbr.noise_strength"),
            )?;
        }
    }
    Ok(())
}

fn validate_spec(spec: &CharacterPaintSpec) -> Result<(), ModelError> {
    if !spec.bump_strength.is_finite() || !(0.0..=2.0).contains(&spec.bump_strength) {
        return Err(invalid(
            "character_paint bump_strength must be finite in 0.0..=2.0",
        ));
    }
    for (idx, rule) in spec.zones.iter().enumerate() {
        validate_zone_material(&rule.material, idx)?;
        if let CharacterZoneTarget::HeightBand {
            z_min_frac,
            z_max_frac,
            blend_width,
        } = &rule.target
            && (!z_min_frac.is_finite()
                || !z_max_frac.is_finite()
                || !blend_width.is_finite()
                || *blend_width < 0.0
                || *z_min_frac > *z_max_frac)
        {
            return Err(invalid(format!(
                "character_paint zones[{idx}] HeightBand requires finite z_min_frac <= z_max_frac and blend_width >= 0"
            )));
        }
    }
    if let Some(fp) = &spec.facial_paint {
        validate_rgb(fp.iris_color, "facial_paint.iris_color")?;
        validate_rgb(fp.brow_color, "facial_paint.brow_color")?;
        validate_rgb(fp.lip_color, "facial_paint.lip_color")?;
        validate_unit_f32(fp.eye_z_frac, "facial_paint.eye_z_frac")?;
        if !fp.eye_half_spacing_frac.is_finite()
            || !(0.005..=0.25).contains(&fp.eye_half_spacing_frac)
        {
            return Err(invalid(
                "character_paint facial_paint.eye_half_spacing_frac must be finite in 0.005..=0.25",
            ));
        }
        if let Some(wp) = fp.war_paint_color {
            validate_rgb(wp, "facial_paint.war_paint_color")?;
        }
    }
    if let Some(belt) = &spec.belt {
        validate_unit_f32(belt.z_frac, "belt.z_frac")?;
        if !belt.half_width_frac.is_finite() || !(0.002..=0.25).contains(&belt.half_width_frac) {
            return Err(invalid(
                "character_paint belt.half_width_frac must be finite in 0.002..=0.25",
            ));
        }
        validate_rgb(belt.leather_color, "belt.leather_color")?;
        validate_rgb(belt.buckle_color, "belt.buckle_color")?;
    }
    Ok(())
}

fn normalized_roles(raw: &BTreeMap<String, Vec<FaceId>>) -> BTreeMap<String, BTreeSet<FaceId>> {
    let mut out: BTreeMap<String, BTreeSet<FaceId>> = BTreeMap::new();
    for (k, faces) in raw {
        let key = k.strip_prefix('$').unwrap_or(k).to_ascii_lowercase();
        out.entry(key).or_default().extend(faces.iter().copied());
    }
    out
}

fn union_roles(roles: &BTreeMap<String, BTreeSet<FaceId>>, names: &[&str]) -> BTreeSet<FaceId> {
    let mut out = BTreeSet::new();
    for name in names {
        if let Some(set) = roles.get(*name) {
            out.extend(set.iter().copied());
        }
    }
    out
}

// ============================================================================
// 5. Smooth Vertex Normals, Local Curvature Proxy & Character Bounds
// ============================================================================

fn compute_smooth_normals_and_curvature(
    triangulation: &Triangulation,
) -> (Vec<[f64; 3]>, Vec<f64>) {
    let num_verts = triangulation.mesh.positions.len();
    let mut v_normals = vec![[0.0_f64; 3]; num_verts];
    let mut deg_counts = vec![0u32; num_verts];

    for tri in &triangulation.mesh.triangles {
        let i0 = tri[0] as usize;
        let i1 = tri[1] as usize;
        let i2 = tri[2] as usize;
        let p0 = triangulation.mesh.positions[i0].map(f64::from);
        let p1 = triangulation.mesh.positions[i1].map(f64::from);
        let p2 = triangulation.mesh.positions[i2].map(f64::from);
        let n = cross(sub64(p1, p0), sub64(p2, p0));
        for vi in [i0, i1, i2] {
            v_normals[vi][0] += n[0];
            v_normals[vi][1] += n[1];
            v_normals[vi][2] += n[2];
            deg_counts[vi] += 2;
        }
    }

    for n in &mut v_normals {
        *n = normalize64(*n).unwrap_or([0.0, 0.0, 1.0]);
    }

    // Build compact CSR neighbor table sorted & deduped in ascending vertex index order
    // (100% bit-exact to global directed_edges sort+dedup while avoiding O(E log E) u64 sort).
    let mut offsets = Vec::with_capacity(num_verts + 1);
    let mut total_edges = 0usize;
    for &c in &deg_counts {
        offsets.push(total_edges);
        total_edges += c as usize;
    }
    offsets.push(total_edges);

    let mut write_pos = offsets[..num_verts].to_vec();
    let mut neighbors = vec![0u32; total_edges];
    for tri in &triangulation.mesh.triangles {
        let a = tri[0];
        let b = tri[1];
        let c = tri[2];
        let ia = a as usize;
        let ib = b as usize;
        let ic = c as usize;
        neighbors[write_pos[ia]] = b;
        write_pos[ia] += 1;
        neighbors[write_pos[ia]] = c;
        write_pos[ia] += 1;
        neighbors[write_pos[ib]] = a;
        write_pos[ib] += 1;
        neighbors[write_pos[ib]] = c;
        write_pos[ib] += 1;
        neighbors[write_pos[ic]] = a;
        write_pos[ic] += 1;
        neighbors[write_pos[ic]] = b;
        write_pos[ic] += 1;
    }

    // Deduplicate each vertex's tiny neighbor slice in ascending u32 order and record unique end.
    let mut uniq_ends = vec![0usize; num_verts];
    let mut raw_curv = vec![0.5_f64; num_verts];
    for vi in 0..num_verts {
        let start = offsets[vi];
        let end = offsets[vi + 1];
        if start == end {
            uniq_ends[vi] = start;
            continue;
        }
        let slice = &mut neighbors[start..end];
        slice.sort_unstable();
        let mut w = 1usize;
        for r in 1..slice.len() {
            if slice[r] != slice[w - 1] {
                slice[w] = slice[r];
                w += 1;
            }
        }
        uniq_ends[vi] = start + w;

        let n_v = v_normals[vi];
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
            let signed = (-dot(offset_sum, n_v) / edge_len_sum).clamp(-1.0, 1.0);
            raw_curv[vi] = (0.5 + 0.5 * (signed * 2.4).clamp(-1.0, 1.0)).clamp(0.0, 1.0);
        }
    }

    // One gentle neighbor smoothing pass to keep curvature clean and organic.
    let mut smooth_curv = raw_curv.clone();
    for vi in 0..num_verts {
        let start = offsets[vi];
        let end = uniq_ends[vi];
        let deg = end - start;
        if deg > 0 {
            let mut sum = 0.0_f64;
            for &ni_u32 in &neighbors[start..end] {
                sum += raw_curv[ni_u32 as usize];
            }
            smooth_curv[vi] = 0.65 * raw_curv[vi] + 0.35 * (sum / deg as f64);
        }
    }

    (v_normals, smooth_curv)
}

fn compute_character_bounds(
    mesh: &PolyMesh,
    positions: &[[f32; 3]],
    head_faces: &BTreeSet<FaceId>,
) -> CharacterBounds {
    let mut min = [f64::INFINITY; 3];
    let mut max = [f64::NEG_INFINITY; 3];
    for p in positions {
        for k in 0..3 {
            let v = f64::from(p[k]);
            min[k] = min[k].min(v);
            max[k] = max[k].max(v);
        }
    }
    let center = [
        0.5 * (min[0] + max[0]),
        0.5 * (min[1] + max[1]),
        0.5 * (min[2] + max[2]),
    ];
    let height = (max[2] - min[2]).max(1e-4);
    let inv_height = 1.0 / height;
    let span_y = (max[1] - min[1]).max(1e-4);

    // Optional head bounds derived from `$head`/`$face` roles when present.
    let mut head_min = [f64::INFINITY; 3];
    let mut head_max = [f64::NEG_INFINITY; 3];
    let mut head_vert_count = 0usize;
    for fid in head_faces {
        if let Some(face) = mesh.faces.get(fid) {
            for vid in &face.vertices {
                if let Some(&p) = mesh.vertices.get(vid) {
                    for k in 0..3 {
                        let v = f64::from(p[k]);
                        head_min[k] = head_min[k].min(v);
                        head_max[k] = head_max[k].max(v);
                    }
                    head_vert_count += 1;
                }
            }
        }
    }

    let (head_center_x, head_center_y, head_z_min_frac, head_z_max_frac) = if head_vert_count > 0 {
        (
            0.5 * (head_min[0] + head_max[0]),
            0.5 * (head_min[1] + head_max[1]),
            ((head_min[2] - min[2]) * inv_height).clamp(0.0, 1.0),
            ((head_max[2] - min[2]) * inv_height).clamp(0.0, 1.0),
        )
    } else {
        (center[0], center[1], 0.84, 1.0)
    };

    // Adaptive wolf eye coordinates (works both with and without head role).
    let (wolf_eye_z, wolf_eye_y_min, wolf_eye_x) = if head_vert_count > 0 {
        let hz = (head_max[2] - head_min[2]).max(1e-4);
        let hx = (head_max[0] - head_min[0]).max(1e-4);
        (
            head_min[2] + 0.52 * hz,
            head_min[1] + 0.25 * (head_max[1] - head_min[1]),
            (0.24 * hx).clamp(0.035 * height, 0.095 * height),
        )
    } else {
        (
            min[2] + 0.855 * height,
            center[1] + 0.42 * (max[1] - center[1]),
            0.062 * height,
        )
    };

    CharacterBounds {
        min,
        max,
        center,
        height,
        inv_height,
        span_y,
        head_center_x,
        head_center_y,
        head_z_min_frac,
        head_z_max_frac,
        has_head_role: head_vert_count > 0,
        wolf_eye_z,
        wolf_eye_y_min,
        wolf_eye_x,
    }
}

// ============================================================================
// 6. Preset Zone & Overlay Construction
// ============================================================================

fn build_preset_zones(
    spec: &CharacterPaintSpec,
    roles: &BTreeMap<String, BTreeSet<FaceId>>,
) -> Vec<PreparedZone> {
    let mut zones = Vec::new();

    let head_neck = union_roles(roles, &["head", "face", "neck"]);
    let hands = union_roles(roles, &["hand_l", "hand_r", "hands"]);
    let torso_chest = union_roles(roles, &["torso", "chest"]);
    let pelvis_legs = union_roles(roles, &["pelvis", "leg_l", "leg_r", "legs"]);
    let arms = union_roles(roles, &["arm_l", "arm_r", "arms"]);
    let feet = union_roles(roles, &["foot_l", "foot_r", "feet"]);
    let legs = union_roles(roles, &["leg_l", "leg_r", "legs"]);
    let has_biped_roles = !head_neck.is_empty() || !torso_chest.is_empty() || !legs.is_empty();

    match spec.preset {
        CharacterPaintPreset::FrontierRanger => {
            let trousers = CharacterZoneMaterial::WovenCloth {
                color: [0.25, 0.22, 0.19],
                weave_scale: 46.0,
                roughness: 0.84,
            };
            let tunic = CharacterZoneMaterial::WovenCloth {
                color: [0.19, 0.31, 0.17],
                weave_scale: 42.0,
                roughness: 0.80,
            };
            let boots = CharacterZoneMaterial::StitchedLeather {
                color: [0.24, 0.15, 0.09],
                stitch_color: [0.48, 0.36, 0.23],
                roughness: 0.62,
            };
            let bracers = CharacterZoneMaterial::StitchedLeather {
                color: [0.27, 0.17, 0.10],
                stitch_color: [0.52, 0.39, 0.24],
                roughness: 0.58,
            };
            let skin = CharacterZoneMaterial::Skin {
                tone: [0.78, 0.58, 0.46],
                warmth: 0.36,
                roughness: 0.50,
            };

            if has_biped_roles {
                // Base cloth fallback so every face is covered cleanly.
                zones.push(PreparedZone {
                    target: PreparedTarget::All,
                    material: trousers.clone(),
                });
                if !torso_chest.is_empty() {
                    zones.push(PreparedZone {
                        target: PreparedTarget::Faces(torso_chest),
                        material: tunic.clone(),
                    });
                }
                if !arms.is_empty() {
                    zones.push(PreparedZone {
                        target: PreparedTarget::Faces(arms.clone()),
                        material: tunic,
                    });
                    zones.push(PreparedZone {
                        target: PreparedTarget::FacesAndHeight {
                            faces: arms,
                            z_min: 0.0,
                            z_max: 0.68,
                            blend: 0.025,
                        },
                        material: bracers,
                    });
                }
                if !pelvis_legs.is_empty() {
                    zones.push(PreparedZone {
                        target: PreparedTarget::Faces(pelvis_legs),
                        material: trousers,
                    });
                }
                if !legs.is_empty() {
                    zones.push(PreparedZone {
                        target: PreparedTarget::FacesAndHeight {
                            faces: legs,
                            z_min: 0.0,
                            z_max: 0.21,
                            blend: 0.022,
                        },
                        material: boots.clone(),
                    });
                }
                if !feet.is_empty() {
                    zones.push(PreparedZone {
                        target: PreparedTarget::Faces(feet),
                        material: boots,
                    });
                }
                let mut skin_faces = head_neck;
                skin_faces.extend(hands);
                if !skin_faces.is_empty() {
                    zones.push(PreparedZone {
                        target: PreparedTarget::Faces(skin_faces),
                        material: skin,
                    });
                }
            } else {
                zones.push(PreparedZone {
                    target: PreparedTarget::All,
                    material: trousers,
                });
                zones.push(PreparedZone {
                    target: PreparedTarget::HeightBand {
                        z_min: 0.0,
                        z_max: 0.22,
                        blend: 0.025,
                    },
                    material: boots,
                });
                zones.push(PreparedZone {
                    target: PreparedTarget::HeightBand {
                        z_min: 0.53,
                        z_max: 0.85,
                        blend: 0.025,
                    },
                    material: tunic,
                });
                zones.push(PreparedZone {
                    target: PreparedTarget::HeightBand {
                        z_min: 0.85,
                        z_max: 1.0,
                        blend: 0.02,
                    },
                    material: skin,
                });
            }
        }
        CharacterPaintPreset::ArmoredKnight => {
            let gambeson = CharacterZoneMaterial::WovenCloth {
                color: [0.18, 0.20, 0.27],
                weave_scale: 48.0,
                roughness: 0.82,
            };
            let steel = CharacterZoneMaterial::ForgedMetal {
                color: [0.64, 0.67, 0.71],
                metallic: 0.88,
                roughness: 0.28,
                wear: 0.42,
            };
            let gauntlets = CharacterZoneMaterial::ForgedMetal {
                color: [0.56, 0.59, 0.64],
                metallic: 0.90,
                roughness: 0.30,
                wear: 0.48,
            };
            let leather = CharacterZoneMaterial::StitchedLeather {
                color: [0.21, 0.13, 0.09],
                stitch_color: [0.46, 0.35, 0.22],
                roughness: 0.58,
            };
            let skin = CharacterZoneMaterial::Skin {
                tone: [0.76, 0.57, 0.46],
                warmth: 0.30,
                roughness: 0.52,
            };

            if has_biped_roles {
                zones.push(PreparedZone {
                    target: PreparedTarget::All,
                    material: gambeson.clone(),
                });
                if !torso_chest.is_empty() {
                    zones.push(PreparedZone {
                        target: PreparedTarget::Faces(torso_chest),
                        material: steel.clone(),
                    });
                }
                if !arms.is_empty() {
                    zones.push(PreparedZone {
                        target: PreparedTarget::Faces(arms),
                        material: steel.clone(),
                    });
                }
                if !pelvis_legs.is_empty() {
                    zones.push(PreparedZone {
                        target: PreparedTarget::Faces(pelvis_legs),
                        material: gambeson,
                    });
                }
                if !legs.is_empty() {
                    zones.push(PreparedZone {
                        target: PreparedTarget::FacesAndHeight {
                            faces: legs,
                            z_min: 0.0,
                            z_max: 0.26,
                            blend: 0.02,
                        },
                        material: steel.clone(),
                    });
                }
                if !feet.is_empty() {
                    zones.push(PreparedZone {
                        target: PreparedTarget::Faces(feet),
                        material: steel,
                    });
                }
                if !hands.is_empty() {
                    zones.push(PreparedZone {
                        target: PreparedTarget::Faces(hands),
                        material: gauntlets,
                    });
                }
                if !head_neck.is_empty() {
                    zones.push(PreparedZone {
                        target: PreparedTarget::Faces(head_neck),
                        material: skin,
                    });
                }
            } else {
                zones.push(PreparedZone {
                    target: PreparedTarget::All,
                    material: gambeson,
                });
                zones.push(PreparedZone {
                    target: PreparedTarget::HeightBand {
                        z_min: 0.0,
                        z_max: 0.26,
                        blend: 0.02,
                    },
                    material: steel.clone(),
                });
                zones.push(PreparedZone {
                    target: PreparedTarget::HeightBand {
                        z_min: 0.48,
                        z_max: 0.56,
                        blend: 0.02,
                    },
                    material: leather,
                });
                zones.push(PreparedZone {
                    target: PreparedTarget::HeightBand {
                        z_min: 0.54,
                        z_max: 0.85,
                        blend: 0.022,
                    },
                    material: steel,
                });
                zones.push(PreparedZone {
                    target: PreparedTarget::HeightBand {
                        z_min: 0.85,
                        z_max: 1.0,
                        blend: 0.02,
                    },
                    material: skin,
                });
            }
        }
        CharacterPaintPreset::StylizedHero => {
            let trousers = CharacterZoneMaterial::WovenCloth {
                color: [0.46, 0.39, 0.31],
                weave_scale: 36.0,
                roughness: 0.78,
            };
            let tunic = CharacterZoneMaterial::WovenCloth {
                color: [0.16, 0.40, 0.66],
                weave_scale: 34.0,
                roughness: 0.72,
            };
            let boots = CharacterZoneMaterial::StitchedLeather {
                color: [0.34, 0.18, 0.10],
                stitch_color: [0.68, 0.52, 0.32],
                roughness: 0.56,
            };
            let skin = CharacterZoneMaterial::Skin {
                tone: [0.84, 0.65, 0.53],
                warmth: 0.42,
                roughness: 0.46,
            };

            if has_biped_roles {
                zones.push(PreparedZone {
                    target: PreparedTarget::All,
                    material: trousers.clone(),
                });
                if !torso_chest.is_empty() {
                    zones.push(PreparedZone {
                        target: PreparedTarget::Faces(torso_chest),
                        material: tunic.clone(),
                    });
                }
                if !arms.is_empty() {
                    zones.push(PreparedZone {
                        target: PreparedTarget::Faces(arms.clone()),
                        material: tunic,
                    });
                    zones.push(PreparedZone {
                        target: PreparedTarget::FacesAndHeight {
                            faces: arms,
                            z_min: 0.0,
                            z_max: 0.68,
                            blend: 0.025,
                        },
                        material: boots.clone(),
                    });
                }
                if !pelvis_legs.is_empty() {
                    zones.push(PreparedZone {
                        target: PreparedTarget::Faces(pelvis_legs),
                        material: trousers,
                    });
                }
                if !legs.is_empty() {
                    zones.push(PreparedZone {
                        target: PreparedTarget::FacesAndHeight {
                            faces: legs,
                            z_min: 0.0,
                            z_max: 0.22,
                            blend: 0.022,
                        },
                        material: boots.clone(),
                    });
                }
                if !feet.is_empty() {
                    zones.push(PreparedZone {
                        target: PreparedTarget::Faces(feet),
                        material: boots,
                    });
                }
                let mut skin_faces = head_neck;
                skin_faces.extend(hands);
                if !skin_faces.is_empty() {
                    zones.push(PreparedZone {
                        target: PreparedTarget::Faces(skin_faces),
                        material: skin,
                    });
                }
            } else {
                zones.push(PreparedZone {
                    target: PreparedTarget::All,
                    material: trousers,
                });
                zones.push(PreparedZone {
                    target: PreparedTarget::HeightBand {
                        z_min: 0.0,
                        z_max: 0.22,
                        blend: 0.025,
                    },
                    material: boots,
                });
                zones.push(PreparedZone {
                    target: PreparedTarget::HeightBand {
                        z_min: 0.53,
                        z_max: 0.84,
                        blend: 0.025,
                    },
                    material: tunic,
                });
                zones.push(PreparedZone {
                    target: PreparedTarget::HeightBand {
                        z_min: 0.84,
                        z_max: 1.0,
                        blend: 0.02,
                    },
                    material: skin,
                });
            }
        }
        CharacterPaintPreset::TimberWolf => {
            zones.push(PreparedZone {
                target: PreparedTarget::All,
                material: CharacterZoneMaterial::FurCoat {
                    primary_color: [0.43, 0.42, 0.39],
                    belly_color: [0.79, 0.75, 0.67],
                    accent_color: [0.14, 0.14, 0.16],
                    strand_scale: 22.0,
                },
            });
        }
        CharacterPaintPreset::Custom => {
            zones.push(PreparedZone {
                target: PreparedTarget::All,
                material: CharacterZoneMaterial::CustomPbr {
                    albedo: [0.62, 0.60, 0.58],
                    metallic: 0.0,
                    roughness: 0.65,
                    noise_strength: 0.20,
                },
            });
        }
    }

    // Layer user zone overrides in exact caller order.
    for rule in &spec.zones {
        let target = match &rule.target {
            CharacterZoneTarget::All => PreparedTarget::All,
            CharacterZoneTarget::Faces(fids) => {
                PreparedTarget::Faces(fids.iter().copied().collect())
            }
            CharacterZoneTarget::HeightBand {
                z_min_frac,
                z_max_frac,
                blend_width,
            } => PreparedTarget::HeightBand {
                z_min: f64::from(*z_min_frac),
                z_max: f64::from(*z_max_frac),
                blend: f64::from(*blend_width),
            },
        };
        zones.push(PreparedZone {
            target,
            material: rule.material.clone(),
        });
    }

    zones
}

fn prepare_face_overlay(
    spec: &CharacterPaintSpec,
    bounds: &CharacterBounds,
) -> PreparedFaceOverlay {
    if spec.preset == CharacterPaintPreset::TimberWolf {
        if let Some(fp) = &spec.facial_paint {
            return PreparedFaceOverlay {
                enabled: fp.enabled,
                is_wolf: true,
                iris_color: fp.iris_color.map(f64::from),
                brow_color: fp.brow_color.map(f64::from),
                lip_color: fp.lip_color.map(f64::from),
                eye_z_frac: f64::from(fp.eye_z_frac),
                eye_half_spacing_frac: f64::from(fp.eye_half_spacing_frac),
                war_paint_color: fp.war_paint_color.map(|c| c.map(f64::from)),
            };
        }
        return PreparedFaceOverlay {
            enabled: true,
            is_wolf: true,
            iris_color: [0.88, 0.58, 0.14],
            brow_color: [0.14, 0.14, 0.16],
            lip_color: [0.08, 0.07, 0.07],
            eye_z_frac: 0.855,
            eye_half_spacing_frac: 0.062,
            war_paint_color: None,
        };
    }

    let fp = match &spec.facial_paint {
        Some(fp) => fp.clone(),
        None => match spec.preset {
            CharacterPaintPreset::FrontierRanger => FacialPaintSpec {
                enabled: true,
                iris_color: [0.22, 0.44, 0.30],
                brow_color: [0.18, 0.12, 0.08],
                lip_color: [0.64, 0.36, 0.33],
                ..FacialPaintSpec::default()
            },
            CharacterPaintPreset::ArmoredKnight => FacialPaintSpec {
                enabled: true,
                iris_color: [0.24, 0.42, 0.62],
                brow_color: [0.16, 0.12, 0.09],
                lip_color: [0.60, 0.35, 0.33],
                ..FacialPaintSpec::default()
            },
            CharacterPaintPreset::StylizedHero => FacialPaintSpec {
                enabled: true,
                iris_color: [0.18, 0.56, 0.52],
                brow_color: [0.16, 0.11, 0.07],
                lip_color: [0.68, 0.38, 0.36],
                ..FacialPaintSpec::default()
            },
            CharacterPaintPreset::Custom => FacialPaintSpec {
                enabled: false,
                ..FacialPaintSpec::default()
            },
            CharacterPaintPreset::TimberWolf => unreachable!(),
        },
    };

    // Keep user's eye_z_frac when inside the head band; auto-adapt if a cropped/custom head lies elsewhere.
    let mut eye_z_frac = f64::from(fp.eye_z_frac);
    let head_span = bounds.head_z_max_frac - bounds.head_z_min_frac;
    if head_span > 0.03
        && (eye_z_frac < bounds.head_z_min_frac + 0.01
            || eye_z_frac > bounds.head_z_max_frac - 0.01)
    {
        eye_z_frac = bounds.head_z_min_frac + 0.48 * head_span;
    }

    PreparedFaceOverlay {
        enabled: fp.enabled,
        is_wolf: false,
        iris_color: fp.iris_color.map(f64::from),
        brow_color: fp.brow_color.map(f64::from),
        lip_color: fp.lip_color.map(f64::from),
        eye_z_frac,
        eye_half_spacing_frac: f64::from(fp.eye_half_spacing_frac),
        war_paint_color: fp.war_paint_color.map(|c| c.map(f64::from)),
    }
}

fn prepare_belt_overlay(spec: &CharacterPaintSpec) -> PreparedBeltOverlay {
    let belt = match &spec.belt {
        Some(b) => b.clone(),
        None => match spec.preset {
            CharacterPaintPreset::FrontierRanger => BeltPaintSpec::default(),
            CharacterPaintPreset::ArmoredKnight => BeltPaintSpec {
                enabled: true,
                z_frac: 0.53,
                half_width_frac: 0.026,
                leather_color: [0.20, 0.12, 0.08],
                buckle_color: [0.85, 0.69, 0.28],
            },
            CharacterPaintPreset::StylizedHero => BeltPaintSpec {
                enabled: true,
                z_frac: 0.53,
                half_width_frac: 0.026,
                leather_color: [0.30, 0.16, 0.09],
                buckle_color: [0.88, 0.72, 0.26],
            },
            CharacterPaintPreset::TimberWolf | CharacterPaintPreset::Custom => BeltPaintSpec {
                enabled: false,
                ..BeltPaintSpec::default()
            },
        },
    };
    PreparedBeltOverlay {
        enabled: belt.enabled,
        z_frac: f64::from(belt.z_frac),
        half_width_frac: f64::from(belt.half_width_frac),
        leather_color: belt.leather_color.map(f64::from),
        buckle_color: belt.buckle_color.map(f64::from),
    }
}

// ============================================================================
// 7. Procedural Zone Material Evaluators (Full PBR + Fast Height-Only)
// ============================================================================

#[inline]
fn height_band_weight(z_frac: f64, z_min: f64, z_max: f64, blend: f64) -> f64 {
    if blend <= 1e-6 {
        return if z_frac >= z_min && z_frac <= z_max {
            1.0
        } else {
            0.0
        };
    }
    let half = 0.5 * blend;
    let lo = if z_min <= 0.0 {
        1.0
    } else {
        smoothstep(z_min - half, z_min + half, z_frac)
    };
    let hi = if z_max >= 1.0 {
        1.0
    } else {
        1.0 - smoothstep(z_max - half, z_max + half, z_frac)
    };
    (lo * hi).clamp(0.0, 1.0)
}

#[inline]
fn triplanar_weave_weights(n: [f64; 3]) -> (f64, f64, f64, f64) {
    let wx = n[0] * n[0];
    let wy = n[1] * n[1];
    let wz = n[2] * n[2];
    let inv = 1.0 / (wx + wy + wz).max(1e-6);
    (wx, wy, wz, inv)
}

#[inline]
fn triplanar_weave_with_weights(
    p_scaled: [f64; 3],
    wx: f64,
    wy: f64,
    wz: f64,
    inv: f64,
) -> (f64, f64) {
    // Evaluate each axis's trig terms once instead of twice across the 3 projection planes.
    let s0 = (p_scaled[0] * std::f64::consts::TAU).sin();
    let s1 = (p_scaled[1] * std::f64::consts::TAU).sin();
    let s2 = (p_scaled[2] * std::f64::consts::TAU).sin();
    let c0 = (p_scaled[0] * std::f64::consts::PI).cos();
    let c1 = (p_scaled[1] * std::f64::consts::PI).cos();
    let c2 = (p_scaled[2] * std::f64::consts::PI).cos();
    let w0 = s0 * s0;
    let w1 = s1 * s1;
    let w2 = s2 * s2;

    let alt_x = (c1 * c2).signum() * 0.5 + 0.5;
    let sx = lerp(w1, w2, alt_x);
    let hx = (1.0 - w1) * (1.0 - w2);

    let alt_y = (c0 * c2).signum() * 0.5 + 0.5;
    let sy = lerp(w0, w2, alt_y);
    let hy = (1.0 - w0) * (1.0 - w2);

    let alt_z = (c0 * c1).signum() * 0.5 + 0.5;
    let sz = lerp(w0, w1, alt_z);
    let hz = (1.0 - w0) * (1.0 - w1);

    (
        (sx * wx + sy * wy + sz * wz) * inv,
        (hx * wx + hy * wy + hz * wz) * inv,
    )
}

#[inline]
fn triplanar_weave(p_scaled: [f64; 3], n: [f64; 3]) -> (f64, f64) {
    let (wx, wy, wz, inv) = triplanar_weave_weights(n);
    triplanar_weave_with_weights(p_scaled, wx, wy, wz, inv)
}

#[inline]
fn triplanar_weave_strand_with_weights(
    p_scaled: [f64; 3],
    wx: f64,
    wy: f64,
    wz: f64,
    inv: f64,
) -> f64 {
    let s0 = (p_scaled[0] * std::f64::consts::TAU).sin();
    let s1 = (p_scaled[1] * std::f64::consts::TAU).sin();
    let s2 = (p_scaled[2] * std::f64::consts::TAU).sin();
    let c0 = (p_scaled[0] * std::f64::consts::PI).cos();
    let c1 = (p_scaled[1] * std::f64::consts::PI).cos();
    let c2 = (p_scaled[2] * std::f64::consts::PI).cos();
    let w0 = s0 * s0;
    let w1 = s1 * s1;
    let w2 = s2 * s2;

    let sx = lerp(w1, w2, (c1 * c2).signum() * 0.5 + 0.5);
    let sy = lerp(w0, w2, (c0 * c2).signum() * 0.5 + 0.5);
    let sz = lerp(w0, w1, (c0 * c1).signum() * 0.5 + 0.5);
    (sx * wx + sy * wy + sz * wz) * inv
}

#[inline]
fn eval_leather_stitch(pos: [f64; 3], bounds: &CharacterBounds) -> (f64, f64) {
    // Subtle horizontal saddle-stitch seam bands around boots/bracers/leather panels.
    let z_frac = ((pos[2] - bounds.min[2]) * bounds.inv_height).clamp(0.0, 1.0);
    let band_phase = (z_frac * 18.0).rem_euclid(1.0);
    let seam_dist = (band_phase - 0.5).abs();
    let seam_line = 1.0 - smoothstep(0.012, 0.042, seam_dist);
    if seam_line <= 1e-4 {
        return (0.0, 0.0);
    }
    let perim = (pos[0].atan2(pos[1]) * 0.25 + pos[0] * bounds.inv_height * 4.0) * 32.0;
    let dash = (perim * std::f64::consts::PI).sin();
    let thread = seam_line * smoothstep(0.15, 0.55, dash);
    let hole = seam_line * (1.0 - smoothstep(-0.35, 0.15, dash));
    (thread, hole)
}

fn eval_zone_material(
    mat: &CharacterZoneMaterial,
    pos: [f64; 3],
    n: [f64; 3],
    curv: f64,
    bounds: &CharacterBounds,
    seed: u32,
) -> PbrSample {
    let p_norm = scale64(sub64(pos, bounds.min), bounds.inv_height);
    let z_frac = p_norm[2].clamp(0.0, 1.0);

    match mat {
        CharacterZoneMaterial::Skin {
            tone,
            warmth,
            roughness,
        } => {
            let base = tone.map(f64::from);
            let warm = f64::from(*warmth);
            let r_base = f64::from(*roughness);

            let macro_n = fbm3_2(scale64(p_norm, 5.5), seed.wrapping_add(11));
            let pore_n = noise3(scale64(p_norm, 90.0), seed.wrapping_add(23));

            // Subtle subsurface warmth in cheeks, nose, knuckles, and convex ridges.
            let ridge_blush = smoothstep(0.50, 0.78, curv) * warm * 0.16;
            let front_cheek = smoothstep(0.25, 0.85, n[1])
                * smoothstep(bounds.head_z_min_frac, bounds.head_z_max_frac, z_frac)
                * warm
                * 0.12;
            let warm_tint = [
                (base[0] * 1.12).min(1.0),
                (base[1] * 0.88).clamp(0.0, 1.0),
                (base[2] * 0.84).clamp(0.0, 1.0),
            ];
            let mut albedo = lerp_rgb(
                base,
                warm_tint,
                (ridge_blush + front_cheek).clamp(0.0, 0.45),
            );
            albedo = scale_rgb(albedo, 0.94 + 0.10 * macro_n + 0.025 * (pore_n - 0.5));

            let rough = (r_base + (macro_n - 0.5) * 0.06 + (pore_n - 0.5) * 0.04).clamp(0.18, 0.92);
            let ao_mul = 0.96 + 0.04 * pore_n;
            let height = (pore_n - 0.5) * 0.045 + (macro_n - 0.5) * 0.02;
            PbrSample {
                albedo,
                roughness: rough,
                metallic: 0.0,
                ao_mul,
                height,
            }
        }
        CharacterZoneMaterial::WovenCloth {
            color,
            weave_scale,
            roughness,
        } => {
            let base = color.map(f64::from);
            let scale = f64::from(*weave_scale);
            let r_base = f64::from(*roughness);

            let (strand, hollow) = triplanar_weave(scale64(p_norm, scale), n);
            let fold_n = fbm3_2(scale64(p_norm, 6.0), seed.wrapping_add(41));
            let edge_fade = smoothstep(0.54, 0.85, curv) * 0.12;
            let faded = lerp_rgb(base, scale_rgb(base, 1.22), edge_fade);
            let albedo = scale_rgb(faded, 0.88 + 0.14 * strand + 0.08 * (fold_n - 0.5));
            let rough =
                (r_base + 0.07 * hollow - 0.04 * strand + (fold_n - 0.5) * 0.05).clamp(0.35, 0.98);
            let ao_mul = (1.0 - 0.14 * hollow).clamp(0.75, 1.0);
            let height = (strand - 0.5) * 0.14 + (fold_n - 0.5) * 0.04;
            PbrSample {
                albedo,
                roughness: rough,
                metallic: 0.0,
                ao_mul,
                height,
            }
        }
        CharacterZoneMaterial::StitchedLeather {
            color,
            stitch_color,
            roughness,
        } => {
            let base = color.map(f64::from);
            let stitch = stitch_color.map(f64::from);
            let r_base = f64::from(*roughness);

            let patina = fbm3_2(scale64(p_norm, 7.5), seed.wrapping_add(67));
            let g1 = noise3(scale64(p_norm, 54.0), seed.wrapping_add(73));
            let g2 = noise3(scale64(p_norm, 108.0), seed.wrapping_add(89));
            let pebble = 1.0 - ((g1 * 2.0 - 1.0).abs() * 0.72 + (g2 * 2.0 - 1.0).abs() * 0.28);

            // Subtle convex edge burnishing / wear.
            let edge_wear = smoothstep(0.54, 0.84, curv) * 0.30;
            let worn_col = [
                (base[0] * 1.38 + 0.05).min(1.0),
                (base[1] * 1.28 + 0.03).min(1.0),
                (base[2] * 1.15 + 0.02).min(1.0),
            ];
            let mut albedo = lerp_rgb(base, worn_col, edge_wear);
            albedo = scale_rgb(albedo, 0.86 + 0.16 * pebble + 0.10 * (patina - 0.5));

            let (thread, hole) = eval_leather_stitch(pos, bounds);
            albedo = lerp_rgb(albedo, stitch, thread * 0.90);
            albedo = scale_rgb(albedo, 1.0 - 0.35 * hole);

            let rough = (r_base - 0.10 * edge_wear + (1.0 - pebble) * 0.10 + 0.12 * thread)
                .clamp(0.24, 0.94);
            let ao_mul = (0.90 + 0.10 * pebble - 0.28 * hole).clamp(0.55, 1.0);
            let height = (pebble - 0.5) * 0.16 + 0.16 * thread - 0.14 * hole;
            PbrSample {
                albedo,
                roughness: rough,
                metallic: 0.02,
                ao_mul,
                height,
            }
        }
        CharacterZoneMaterial::ForgedMetal {
            color,
            metallic,
            roughness,
            wear,
        } => {
            let base = color.map(f64::from);
            let m_base = f64::from(*metallic);
            let r_base = f64::from(*roughness);
            let wear_amt = f64::from(*wear);

            // Anisotropic brushed metal grain stretched horizontally around the silhouette.
            let brush_p = [p_norm[0] * 14.0, p_norm[1] * 14.0, p_norm[2] * 86.0];
            let brush = noise3(brush_p, seed.wrapping_add(101));
            let forge = fbm3_2(scale64(p_norm, 9.0), seed.wrapping_add(113));

            let edge_wear = smoothstep(0.53, 0.82, curv) * wear_amt;
            let crevice_patina = smoothstep(0.46, 0.22, curv) * wear_amt;

            let bright_edge = scale_rgb(base, 1.24);
            let dark_patina = scale_rgb(base, 0.52);
            let mut albedo = lerp_rgb(base, bright_edge, edge_wear * 0.70);
            albedo = lerp_rgb(albedo, dark_patina, crevice_patina * 0.65);
            albedo = scale_rgb(albedo, 0.91 + 0.12 * brush + 0.08 * (forge - 0.5));

            let rough = (r_base - 0.12 * edge_wear + 0.22 * crevice_patina + (brush - 0.5) * 0.08)
                .clamp(0.08, 0.88);
            let metal = (m_base + 0.08 * edge_wear - 0.28 * crevice_patina).clamp(0.0, 1.0);
            let ao_mul = (1.0 - 0.22 * crevice_patina).clamp(0.65, 1.0);
            let height = (brush - 0.5) * 0.10 + (forge - 0.5) * 0.08;
            PbrSample {
                albedo,
                roughness: rough,
                metallic: metal,
                ao_mul,
                height,
            }
        }
        CharacterZoneMaterial::FurCoat {
            primary_color,
            belly_color,
            accent_color,
            strand_scale,
        } => {
            let primary = primary_color.map(f64::from);
            let belly = belly_color.map(f64::from);
            let accent = accent_color.map(f64::from);
            let scale = f64::from(*strand_scale);

            // Directional fur flow: rearward (-Y) and slightly downward (-Z).
            let flow_p = [
                p_norm[0] * scale * 1.45,
                (p_norm[1] * 0.36 + p_norm[2] * 0.24) * scale,
                (p_norm[2] * 0.72 - p_norm[1] * 0.22) * scale,
            ];
            let strand_lo = noise3(flow_p, seed.wrapping_add(131));
            let strand_hi = noise3(scale64(flow_p, 2.15), seed.wrapping_add(149));
            let strand = 0.62 * strand_lo + 0.38 * strand_hi;
            let macro_n = fbm3_2(scale64(p_norm, 3.8), seed.wrapping_add(163));

            // Dorsal saddle (dark charcoal along upper back / spine / ear tips).
            let dorsal = smoothstep(0.18, 0.58, n[2] + (macro_n - 0.5) * 0.30)
                * smoothstep(0.32, 0.62, z_frac);
            // Ventral cream belly, chest ruff, inner undersides, and lower paws.
            let paw_mask = 1.0 - smoothstep(0.10, 0.24, z_frac);
            let underside = smoothstep(0.08, 0.52, -n[2] + (macro_n - 0.5) * 0.24);
            let chest_ruff = smoothstep(0.45, 0.85, n[1])
                * smoothstep(0.28, 0.52, z_frac)
                * (1.0 - smoothstep(0.62, 0.78, z_frac))
                * 0.65;
            let ventral = (underside.max(paw_mask * 0.88).max(chest_ruff) * (1.0 - dorsal * 0.7))
                .clamp(0.0, 1.0);

            let mut albedo = lerp_rgb(primary, accent, dorsal * 0.88);
            albedo = lerp_rgb(albedo, belly, ventral * 0.90);
            // Guard-hair ticking variation along individual fur strands.
            albedo = scale_rgb(albedo, 0.78 + 0.36 * strand);

            let rough = (0.86 - 0.14 * strand + 0.05 * (1.0 - macro_n)).clamp(0.52, 0.96);
            let ao_mul = (0.84 + 0.16 * strand).clamp(0.70, 1.0);
            let height = (strand - 0.5) * 0.22;
            PbrSample {
                albedo,
                roughness: rough,
                metallic: 0.0,
                ao_mul,
                height,
            }
        }
        CharacterZoneMaterial::CustomPbr {
            albedo,
            metallic,
            roughness,
            noise_strength,
        } => {
            let base = albedo.map(f64::from);
            let ns = f64::from(*noise_strength);
            let n_val = if ns > 1e-4 {
                fbm3_2(scale64(p_norm, 12.0), seed.wrapping_add(191))
            } else {
                0.5
            };
            let delta = (n_val - 0.5) * ns;
            PbrSample {
                albedo: scale_rgb(base, 1.0 + 0.28 * delta),
                roughness: (f64::from(*roughness) + 0.20 * delta).clamp(0.04, 1.0),
                metallic: f64::from(*metallic).clamp(0.0, 1.0),
                ao_mul: (1.0 - 0.10 * (0.5 - n_val).max(0.0) * ns).clamp(0.75, 1.0),
                height: 0.24 * delta,
            }
        }
    }
}

#[inline]
fn eval_zone_material_height_4(
    mat: &CharacterZoneMaterial,
    pts: [[f64; 3]; 4],
    n: [f64; 3],
    bounds: &CharacterBounds,
    seed: u32,
) -> [f64; 4] {
    let p_norms = pts.map(|pos| scale64(sub64(pos, bounds.min), bounds.inv_height));
    match mat {
        CharacterZoneMaterial::Skin { .. } => {
            let macro_n = fbm3_2_4(&scale4(p_norms, 5.5), seed.wrapping_add(11));
            let pore_n = noise3_4(&scale4(p_norms, 90.0), seed.wrapping_add(23));
            std::array::from_fn(|i| (pore_n[i] - 0.5) * 0.045 + (macro_n[i] - 0.5) * 0.02)
        }
        CharacterZoneMaterial::WovenCloth { weave_scale, .. } => {
            let scale = f64::from(*weave_scale);
            let (wx, wy, wz, inv) = triplanar_weave_weights(n);
            let fold_n = fbm3_2_4(&scale4(p_norms, 6.0), seed.wrapping_add(41));
            std::array::from_fn(|i| {
                let strand = triplanar_weave_strand_with_weights(
                    scale64(p_norms[i], scale),
                    wx,
                    wy,
                    wz,
                    inv,
                );
                (strand - 0.5) * 0.14 + (fold_n[i] - 0.5) * 0.04
            })
        }
        CharacterZoneMaterial::StitchedLeather { .. } => {
            let g1 = noise3_4(&scale4(p_norms, 54.0), seed.wrapping_add(73));
            let g2 = noise3_4(&scale4(p_norms, 108.0), seed.wrapping_add(89));
            std::array::from_fn(|i| {
                let pebble =
                    1.0 - ((g1[i] * 2.0 - 1.0).abs() * 0.72 + (g2[i] * 2.0 - 1.0).abs() * 0.28);
                let (thread, hole) = eval_leather_stitch(pts[i], bounds);
                (pebble - 0.5) * 0.16 + 0.16 * thread - 0.14 * hole
            })
        }
        CharacterZoneMaterial::ForgedMetal { .. } => {
            let brush_pts = p_norms.map(|pn| [pn[0] * 14.0, pn[1] * 14.0, pn[2] * 86.0]);
            let brush = noise3_4(&brush_pts, seed.wrapping_add(101));
            let forge = fbm3_2_4(&scale4(p_norms, 9.0), seed.wrapping_add(113));
            std::array::from_fn(|i| (brush[i] - 0.5) * 0.10 + (forge[i] - 0.5) * 0.08)
        }
        CharacterZoneMaterial::FurCoat { strand_scale, .. } => {
            let scale = f64::from(*strand_scale);
            let flow_pts = p_norms.map(|pn| {
                [
                    pn[0] * scale * 1.45,
                    (pn[1] * 0.36 + pn[2] * 0.24) * scale,
                    (pn[2] * 0.72 - pn[1] * 0.22) * scale,
                ]
            });
            let strand_lo = noise3_4(&flow_pts, seed.wrapping_add(131));
            let strand_hi = noise3_4(&scale4(flow_pts, 2.15), seed.wrapping_add(149));
            std::array::from_fn(|i| {
                let strand = 0.62 * strand_lo[i] + 0.38 * strand_hi[i];
                (strand - 0.5) * 0.22
            })
        }
        CharacterZoneMaterial::CustomPbr { noise_strength, .. } => {
            let ns = f64::from(*noise_strength);
            if ns <= 1e-4 {
                return [0.0; 4];
            }
            let n_val = fbm3_2_4(&scale4(p_norms, 12.0), seed.wrapping_add(191));
            std::array::from_fn(|i| 0.24 * (n_val[i] - 0.5) * ns)
        }
    }
}

/// Evaluates a zone's full center PBR sample together with its 4 finite-difference neighbor heights
/// in one batched pass, sharing 3D noise cell gradient hashes across all 5 nearby points.
#[inline]
fn eval_zone_material_with_fd_heights(
    mat: &CharacterZoneMaterial,
    pts: [[f64; 3]; 5],
    n: [f64; 3],
    curv: f64,
    bounds: &CharacterBounds,
    seed: u32,
) -> (PbrSample, [f64; 4]) {
    let p_norms = pts.map(|pos| scale64(sub64(pos, bounds.min), bounds.inv_height));
    let z_frac = p_norms[0][2].clamp(0.0, 1.0);

    match mat {
        CharacterZoneMaterial::Skin {
            tone,
            warmth,
            roughness,
        } => {
            let base = tone.map(f64::from);
            let warm = f64::from(*warmth);
            let r_base = f64::from(*roughness);

            let macro_n = fbm3_2_5(&scale5(p_norms, 5.5), seed.wrapping_add(11));
            let pore_n = noise3_5(&scale5(p_norms, 90.0), seed.wrapping_add(23));

            let ridge_blush = smoothstep(0.50, 0.78, curv) * warm * 0.16;
            let front_cheek = smoothstep(0.25, 0.85, n[1])
                * smoothstep(bounds.head_z_min_frac, bounds.head_z_max_frac, z_frac)
                * warm
                * 0.12;
            let warm_tint = [
                (base[0] * 1.12).min(1.0),
                (base[1] * 0.88).clamp(0.0, 1.0),
                (base[2] * 0.84).clamp(0.0, 1.0),
            ];
            let mut albedo = lerp_rgb(
                base,
                warm_tint,
                (ridge_blush + front_cheek).clamp(0.0, 0.45),
            );
            albedo = scale_rgb(albedo, 0.94 + 0.10 * macro_n[0] + 0.025 * (pore_n[0] - 0.5));

            let rough =
                (r_base + (macro_n[0] - 0.5) * 0.06 + (pore_n[0] - 0.5) * 0.04).clamp(0.18, 0.92);
            let ao_mul = 0.96 + 0.04 * pore_n[0];
            let height = (pore_n[0] - 0.5) * 0.045 + (macro_n[0] - 0.5) * 0.02;
            let fd_h = std::array::from_fn(|k| {
                let i = k + 1;
                (pore_n[i] - 0.5) * 0.045 + (macro_n[i] - 0.5) * 0.02
            });
            (
                PbrSample {
                    albedo,
                    roughness: rough,
                    metallic: 0.0,
                    ao_mul,
                    height,
                },
                fd_h,
            )
        }
        CharacterZoneMaterial::WovenCloth {
            color,
            weave_scale,
            roughness,
        } => {
            let base = color.map(f64::from);
            let scale = f64::from(*weave_scale);
            let r_base = f64::from(*roughness);

            let (wx, wy, wz, inv) = triplanar_weave_weights(n);
            let (strand0, hollow) =
                triplanar_weave_with_weights(scale64(p_norms[0], scale), wx, wy, wz, inv);
            let fold_n = fbm3_2_5(&scale5(p_norms, 6.0), seed.wrapping_add(41));
            let edge_fade = smoothstep(0.54, 0.85, curv) * 0.12;
            let faded = lerp_rgb(base, scale_rgb(base, 1.22), edge_fade);
            let albedo = scale_rgb(faded, 0.88 + 0.14 * strand0 + 0.08 * (fold_n[0] - 0.5));
            let rough = (r_base + 0.07 * hollow - 0.04 * strand0 + (fold_n[0] - 0.5) * 0.05)
                .clamp(0.35, 0.98);
            let ao_mul = (1.0 - 0.14 * hollow).clamp(0.75, 1.0);
            let height = (strand0 - 0.5) * 0.14 + (fold_n[0] - 0.5) * 0.04;
            let fd_h = std::array::from_fn(|k| {
                let i = k + 1;
                let strand = triplanar_weave_strand_with_weights(
                    scale64(p_norms[i], scale),
                    wx,
                    wy,
                    wz,
                    inv,
                );
                (strand - 0.5) * 0.14 + (fold_n[i] - 0.5) * 0.04
            });
            (
                PbrSample {
                    albedo,
                    roughness: rough,
                    metallic: 0.0,
                    ao_mul,
                    height,
                },
                fd_h,
            )
        }
        CharacterZoneMaterial::StitchedLeather {
            color,
            stitch_color,
            roughness,
        } => {
            let base = color.map(f64::from);
            let stitch = stitch_color.map(f64::from);
            let r_base = f64::from(*roughness);

            let patina = fbm3_2(scale64(p_norms[0], 7.5), seed.wrapping_add(67));
            let g1 = noise3_5(&scale5(p_norms, 54.0), seed.wrapping_add(73));
            let g2 = noise3_5(&scale5(p_norms, 108.0), seed.wrapping_add(89));
            let pebble0 =
                1.0 - ((g1[0] * 2.0 - 1.0).abs() * 0.72 + (g2[0] * 2.0 - 1.0).abs() * 0.28);

            let edge_wear = smoothstep(0.54, 0.84, curv) * 0.30;
            let worn_col = [
                (base[0] * 1.38 + 0.05).min(1.0),
                (base[1] * 1.28 + 0.03).min(1.0),
                (base[2] * 1.15 + 0.02).min(1.0),
            ];
            let mut albedo = lerp_rgb(base, worn_col, edge_wear);
            albedo = scale_rgb(albedo, 0.86 + 0.16 * pebble0 + 0.10 * (patina - 0.5));

            let (thread0, hole0) = eval_leather_stitch(pts[0], bounds);
            albedo = lerp_rgb(albedo, stitch, thread0 * 0.90);
            albedo = scale_rgb(albedo, 1.0 - 0.35 * hole0);

            let rough = (r_base - 0.10 * edge_wear + (1.0 - pebble0) * 0.10 + 0.12 * thread0)
                .clamp(0.24, 0.94);
            let ao_mul = (0.90 + 0.10 * pebble0 - 0.28 * hole0).clamp(0.55, 1.0);
            let height = (pebble0 - 0.5) * 0.16 + 0.16 * thread0 - 0.14 * hole0;
            let fd_h = std::array::from_fn(|k| {
                let i = k + 1;
                let pebble =
                    1.0 - ((g1[i] * 2.0 - 1.0).abs() * 0.72 + (g2[i] * 2.0 - 1.0).abs() * 0.28);
                let (thread, hole) = eval_leather_stitch(pts[i], bounds);
                (pebble - 0.5) * 0.16 + 0.16 * thread - 0.14 * hole
            });
            (
                PbrSample {
                    albedo,
                    roughness: rough,
                    metallic: 0.02,
                    ao_mul,
                    height,
                },
                fd_h,
            )
        }
        CharacterZoneMaterial::ForgedMetal {
            color,
            metallic,
            roughness,
            wear,
        } => {
            let base = color.map(f64::from);
            let m_base = f64::from(*metallic);
            let r_base = f64::from(*roughness);
            let wear_amt = f64::from(*wear);

            let brush_pts = p_norms.map(|pn| [pn[0] * 14.0, pn[1] * 14.0, pn[2] * 86.0]);
            let brush = noise3_5(&brush_pts, seed.wrapping_add(101));
            let forge = fbm3_2_5(&scale5(p_norms, 9.0), seed.wrapping_add(113));

            let edge_wear = smoothstep(0.53, 0.82, curv) * wear_amt;
            let crevice_patina = smoothstep(0.46, 0.22, curv) * wear_amt;

            let bright_edge = scale_rgb(base, 1.24);
            let dark_patina = scale_rgb(base, 0.52);
            let mut albedo = lerp_rgb(base, bright_edge, edge_wear * 0.70);
            albedo = lerp_rgb(albedo, dark_patina, crevice_patina * 0.65);
            albedo = scale_rgb(albedo, 0.91 + 0.12 * brush[0] + 0.08 * (forge[0] - 0.5));

            let rough =
                (r_base - 0.12 * edge_wear + 0.22 * crevice_patina + (brush[0] - 0.5) * 0.08)
                    .clamp(0.08, 0.88);
            let metal = (m_base + 0.08 * edge_wear - 0.28 * crevice_patina).clamp(0.0, 1.0);
            let ao_mul = (1.0 - 0.22 * crevice_patina).clamp(0.65, 1.0);
            let height = (brush[0] - 0.5) * 0.10 + (forge[0] - 0.5) * 0.08;
            let fd_h = std::array::from_fn(|k| {
                let i = k + 1;
                (brush[i] - 0.5) * 0.10 + (forge[i] - 0.5) * 0.08
            });
            (
                PbrSample {
                    albedo,
                    roughness: rough,
                    metallic: metal,
                    ao_mul,
                    height,
                },
                fd_h,
            )
        }
        CharacterZoneMaterial::FurCoat {
            primary_color,
            belly_color,
            accent_color,
            strand_scale,
        } => {
            let primary = primary_color.map(f64::from);
            let belly = belly_color.map(f64::from);
            let accent = accent_color.map(f64::from);
            let scale = f64::from(*strand_scale);

            let flow_pts = p_norms.map(|pn| {
                [
                    pn[0] * scale * 1.45,
                    (pn[1] * 0.36 + pn[2] * 0.24) * scale,
                    (pn[2] * 0.72 - pn[1] * 0.22) * scale,
                ]
            });
            let strand_lo = noise3_5(&flow_pts, seed.wrapping_add(131));
            let strand_hi = noise3_5(&scale5(flow_pts, 2.15), seed.wrapping_add(149));
            let strand0 = 0.62 * strand_lo[0] + 0.38 * strand_hi[0];
            let macro_n = fbm3_2(scale64(p_norms[0], 3.8), seed.wrapping_add(163));

            let dorsal = smoothstep(0.18, 0.58, n[2] + (macro_n - 0.5) * 0.30)
                * smoothstep(0.32, 0.62, z_frac);
            let paw_mask = 1.0 - smoothstep(0.10, 0.24, z_frac);
            let underside = smoothstep(0.08, 0.52, -n[2] + (macro_n - 0.5) * 0.24);
            let chest_ruff = smoothstep(0.45, 0.85, n[1])
                * smoothstep(0.28, 0.52, z_frac)
                * (1.0 - smoothstep(0.62, 0.78, z_frac))
                * 0.65;
            let ventral = (underside.max(paw_mask * 0.88).max(chest_ruff) * (1.0 - dorsal * 0.7))
                .clamp(0.0, 1.0);

            let mut albedo = lerp_rgb(primary, accent, dorsal * 0.88);
            albedo = lerp_rgb(albedo, belly, ventral * 0.90);
            albedo = scale_rgb(albedo, 0.78 + 0.36 * strand0);

            let rough = (0.86 - 0.14 * strand0 + 0.05 * (1.0 - macro_n)).clamp(0.52, 0.96);
            let ao_mul = (0.84 + 0.16 * strand0).clamp(0.70, 1.0);
            let height = (strand0 - 0.5) * 0.22;
            let fd_h = std::array::from_fn(|k| {
                let i = k + 1;
                let strand = 0.62 * strand_lo[i] + 0.38 * strand_hi[i];
                (strand - 0.5) * 0.22
            });
            (
                PbrSample {
                    albedo,
                    roughness: rough,
                    metallic: 0.0,
                    ao_mul,
                    height,
                },
                fd_h,
            )
        }
        CharacterZoneMaterial::CustomPbr {
            albedo,
            metallic,
            roughness,
            noise_strength,
        } => {
            let base = albedo.map(f64::from);
            let ns = f64::from(*noise_strength);
            let (n_val0, fd_h) = if ns > 1e-4 {
                let n_vals = fbm3_2_5(&scale5(p_norms, 12.0), seed.wrapping_add(191));
                let fd = std::array::from_fn(|k| 0.24 * (n_vals[k + 1] - 0.5) * ns);
                (n_vals[0], fd)
            } else {
                (0.5, [0.0; 4])
            };
            let delta = (n_val0 - 0.5) * ns;
            (
                PbrSample {
                    albedo: scale_rgb(base, 1.0 + 0.28 * delta),
                    roughness: (f64::from(*roughness) + 0.20 * delta).clamp(0.04, 1.0),
                    metallic: f64::from(*metallic).clamp(0.0, 1.0),
                    ao_mul: (1.0 - 0.10 * (0.5 - n_val0).max(0.0) * ns).clamp(0.75, 1.0),
                    height: 0.24 * delta,
                },
                fd_h,
            )
        }
    }
}

// ============================================================================
// 8. Belt & Facial Feature Overlays
// ============================================================================

fn apply_belt_overlay(
    sample: &mut PbrSample,
    pos: [f64; 3],
    n: [f64; 3],
    role_flags: u8,
    belt: &PreparedBeltOverlay,
    bounds: &CharacterBounds,
    seed: u32,
) {
    if !belt.enabled || (role_flags & ROLE_FLAG_ARM_OR_HAND) != 0 {
        return;
    }
    let dx = pos[0] - bounds.center[0];
    // Restrict belt to torso cylinder so lowered A-pose arms are never painted.
    if dx.abs() > 0.19 * bounds.height {
        return;
    }

    let z_frac = (pos[2] - bounds.min[2]) * bounds.inv_height;
    let dz_frac = (z_frac - belt.z_frac).abs();
    let hw = belt.half_width_frac;
    if dz_frac > hw * 2.2 {
        return;
    }

    // Subtle contact AO shadow right above and below the leather belt.
    let shadow_ring = smoothstep(hw * 0.85, hw * 1.15, dz_frac)
        * (1.0 - smoothstep(hw * 1.15, hw * 1.85, dz_frac));
    sample.ao_mul *= 1.0 - 0.28 * shadow_ring;

    let feather = (hw * 0.16).max(0.0025);
    let strap_mask = 1.0 - smoothstep(hw - feather, hw + feather, dz_frac);
    if strap_mask > 1e-4 {
        let p_norm = scale64(sub64(pos, bounds.min), bounds.inv_height);
        let grain = noise3(scale64(p_norm, 64.0), seed.wrapping_add(211));
        let edge_ridge = 1.0 - smoothstep(0.65 * hw, 0.92 * hw, dz_frac);
        let leather_col = scale_rgb(belt.leather_color, 0.86 + 0.20 * grain);
        let belt_sample = PbrSample {
            albedo: leather_col,
            roughness: (0.56 + (0.5 - grain) * 0.10).clamp(0.25, 0.88),
            metallic: 0.03,
            ao_mul: 0.94 + 0.06 * grain,
            height: 0.18 * edge_ridge + 0.06 * grain,
        };
        *sample = sample.lerp(belt_sample, strap_mask);
    }

    // Metallic front buckle plate centered on +Y front torso.
    if n[1] > 0.35 && pos[1] > bounds.center[1] {
        let bw = (hw * 1.45).max(0.026) * bounds.height;
        let bh = hw * 1.25 * bounds.height;
        let dz = pos[2] - (bounds.min[2] + belt.z_frac * bounds.height);
        let d_outer = sd_rounded_box(dx, dz, bw, bh, bh * 0.22);
        let d_inner = sd_rounded_box(dx, dz, bw * 0.62, bh * 0.56, bh * 0.10);
        let outer_mask = 1.0 - smoothstep(-0.002 * bounds.height, 0.003 * bounds.height, d_outer);
        if outer_mask > 1e-4 {
            let inner_hole =
                1.0 - smoothstep(-0.0015 * bounds.height, 0.0025 * bounds.height, d_inner);
            let prong = (1.0 - smoothstep(bw * 0.08, bw * 0.16, dx.abs()))
                * (1.0 - smoothstep(bh * 0.65, bh * 0.85, dz.abs()));
            let metal_frame = (outer_mask * (1.0 - inner_hole * (1.0 - prong))).clamp(0.0, 1.0);
            let front_fade = smoothstep(0.35, 0.55, n[1]);
            let weight = metal_frame * front_fade;

            let p_norm = scale64(sub64(pos, bounds.min), bounds.inv_height);
            let brush = noise3(
                [p_norm[0] * 30.0, p_norm[1] * 30.0, p_norm[2] * 90.0],
                seed.wrapping_add(223),
            );
            let buckle_sample = PbrSample {
                albedo: scale_rgb(belt.buckle_color, 0.92 + 0.16 * brush),
                roughness: (0.24 + (0.5 - brush) * 0.08).clamp(0.12, 0.45),
                metallic: 0.90,
                ao_mul: 1.0,
                height: 0.34 + 0.04 * brush,
            };
            *sample = sample.lerp(buckle_sample, weight);

            // Subtle dark cavity inside the open buckle window.
            let inner_cavity = inner_hole * (1.0 - prong) * front_fade;
            sample.ao_mul *= 1.0 - 0.30 * inner_cavity;
        }
    }
}

#[inline]
fn eval_belt_height_delta(
    pos: [f64; 3],
    n: [f64; 3],
    role_flags: u8,
    belt: &PreparedBeltOverlay,
    bounds: &CharacterBounds,
) -> f64 {
    if !belt.enabled || (role_flags & ROLE_FLAG_ARM_OR_HAND) != 0 {
        return 0.0;
    }
    let dx = pos[0] - bounds.center[0];
    if dx.abs() > 0.19 * bounds.height {
        return 0.0;
    }
    let z_frac = (pos[2] - bounds.min[2]) * bounds.inv_height;
    let dz_frac = (z_frac - belt.z_frac).abs();
    let hw = belt.half_width_frac;
    if dz_frac > hw * 1.6 {
        return 0.0;
    }
    let feather = (hw * 0.16).max(0.0025);
    let strap_mask = 1.0 - smoothstep(hw - feather, hw + feather, dz_frac);
    let mut h = 0.18 * strap_mask;
    if n[1] > 0.35 && pos[1] > bounds.center[1] {
        let bw = (hw * 1.45).max(0.026) * bounds.height;
        let bh = hw * 1.25 * bounds.height;
        let dz = pos[2] - (bounds.min[2] + belt.z_frac * bounds.height);
        let d_outer = sd_rounded_box(dx, dz, bw, bh, bh * 0.22);
        let d_inner = sd_rounded_box(dx, dz, bw * 0.62, bh * 0.56, bh * 0.10);
        let outer_mask = 1.0 - smoothstep(-0.002 * bounds.height, 0.003 * bounds.height, d_outer);
        if outer_mask > 1e-4 {
            let inner_hole =
                1.0 - smoothstep(-0.0015 * bounds.height, 0.0025 * bounds.height, d_inner);
            let prong = (1.0 - smoothstep(bw * 0.08, bw * 0.16, dx.abs()))
                * (1.0 - smoothstep(bh * 0.65, bh * 0.85, dz.abs()));
            let frame = (outer_mask * (1.0 - inner_hole * (1.0 - prong))).clamp(0.0, 1.0);
            h += 0.24 * frame * smoothstep(0.35, 0.55, n[1]);
        }
    }
    h
}

/// Evaluates humanoid or wolf facial features. Returns `true` if a facial feature was strongly painted.
fn apply_facial_overlay(
    sample: &mut PbrSample,
    pos: [f64; 3],
    n: [f64; 3],
    role_flags: u8,
    face: &PreparedFaceOverlay,
    bounds: &CharacterBounds,
    seed: u32,
) -> bool {
    if !face.enabled {
        return false;
    }

    if face.is_wolf {
        return apply_wolf_facial_overlay(sample, pos, n, face, bounds, seed);
    }

    let z_frac = (pos[2] - bounds.min[2]) * bounds.inv_height;
    if bounds.has_head_role {
        if (role_flags & ROLE_FLAG_HEAD) == 0 {
            return false;
        }
    } else if z_frac < bounds.head_z_min_frac - 0.02 {
        return false;
    }

    if n[1] <= 0.18 || pos[1] <= bounds.head_center_y {
        return false;
    }
    let front_fade = smoothstep(0.18, 0.38, n[1]);
    let mut painted = false;

    let h = bounds.height;
    let dx = pos[0] - bounds.head_center_x;
    let dx_abs = dx.abs();
    let eye_x = face.eye_half_spacing_frac * h;
    let eye_z = bounds.min[2] + face.eye_z_frac * h;
    let rx = (0.44 * eye_x).max(0.010 * h);
    let rz = (0.31 * eye_x).max(0.0072 * h);

    // 1. Optional war paint stripes across cheekbones below eyes.
    if let Some(wp_col) = face.war_paint_color {
        let wp_z = eye_z - 0.018 * h;
        let in_x = smoothstep(0.45 * eye_x, 0.65 * eye_x, dx_abs)
            * (1.0 - smoothstep(1.70 * eye_x, 1.95 * eye_x, dx_abs));
        let in_z = 1.0 - smoothstep(0.0045 * h, 0.0085 * h, (pos[2] - wp_z).abs());
        let wp_mask = (in_x * in_z * front_fade * 0.88).clamp(0.0, 1.0);
        if wp_mask > 1e-4 {
            let wp_sample = PbrSample {
                albedo: wp_col,
                roughness: 0.72,
                metallic: 0.0,
                ao_mul: 0.96,
                height: sample.height + 0.02,
            };
            *sample = sample.lerp(wp_sample, wp_mask);
            if wp_mask > 0.25 {
                painted = true;
            }
        }
    }

    // 2. Symmetric eyes: sclera, radial iris ring, dark pupil, glossy cornea, upper lash rim.
    let ex = dx_abs - eye_x;
    let ez = pos[2] - eye_z;
    let almond_u = ex / rx;
    let almond_v = (ez / rz) * (1.0 + 0.18 * almond_u.abs());
    let d_almond = almond_u.hypot(almond_v);

    // Subtle upper eyelid crease / lash line.
    if ez > 0.0 {
        let lash = (1.0 - smoothstep(0.88, 1.12, d_almond))
            * smoothstep(0.70, 0.92, d_almond)
            * front_fade;
        if lash > 1e-4 {
            let lash_col = scale_rgb(face.brow_color, 0.55);
            sample.albedo = lerp_rgb(sample.albedo, lash_col, lash * 0.78);
            sample.ao_mul *= 1.0 - 0.30 * lash;
            sample.height -= 0.05 * lash;
        }
    }

    let eye_mask = (1.0 - smoothstep(0.84, 1.02, d_almond)) * front_fade;
    if eye_mask > 1e-4 {
        let iris_r = ex.hypot(ez) / (0.68 * rz);
        let sclera = scale_rgb(
            [0.93, 0.91, 0.88],
            0.92 + 0.08 * (1.0 - (ez / rz).max(0.0) * 0.5),
        );
        let fiber = 0.5 + 0.5 * (ez.atan2(ex) * 14.0).cos();
        let limbal = smoothstep(0.76, 0.98, iris_r);
        let iris_col = lerp_rgb(
            scale_rgb(face.iris_color, 0.86 + 0.28 * fiber),
            scale_rgb(face.iris_color, 0.42),
            limbal * 0.85,
        );
        let iris_mask = 1.0 - smoothstep(0.86, 1.04, iris_r);
        let pupil_mask = 1.0 - smoothstep(0.36, 0.48, iris_r);
        let mut eye_col = lerp_rgb(sclera, iris_col, iris_mask);
        eye_col = lerp_rgb(eye_col, [0.03, 0.03, 0.04], pupil_mask);

        let eye_sample = PbrSample {
            albedo: eye_col,
            roughness: 0.08,
            metallic: 0.0,
            ao_mul: 0.98,
            height: 0.06 * (1.0 - d_almond.min(1.0)),
        };
        *sample = sample.lerp(eye_sample, eye_mask);
        if eye_mask > 0.25 {
            painted = true;
        }
    }

    // 3. Arched eyebrows above each eye.
    let brow_u = ex / (rx * 1.25);
    if brow_u.abs() < 1.15 {
        let brow_center_z = eye_z + 1.52 * rz - 0.28 * rz * brow_u * brow_u;
        let brow_dz = (pos[2] - brow_center_z).abs();
        let brow_thick = 0.30 * rz * (1.0 - 0.35 * brow_u * brow_u).max(0.35);
        let brow_x_env = 1.0 - smoothstep(0.82, 1.08, brow_u.abs());
        let brow_z_env = 1.0 - smoothstep(brow_thick * 0.55, brow_thick * 1.15, brow_dz);
        let brow_mask = (brow_x_env * brow_z_env * front_fade * 0.90).clamp(0.0, 1.0);
        if brow_mask > 1e-4 {
            let p_norm = scale64(sub64(pos, bounds.min), bounds.inv_height);
            let hair_n = noise3(
                [p_norm[0] * 140.0, p_norm[1] * 60.0, p_norm[2] * 60.0],
                seed.wrapping_add(251),
            );
            let brow_sample = PbrSample {
                albedo: scale_rgb(face.brow_color, 0.84 + 0.28 * hair_n),
                roughness: 0.78,
                metallic: 0.0,
                ao_mul: 0.90,
                height: sample.height + 0.08 * brow_mask,
            };
            *sample = sample.lerp(brow_sample, brow_mask);
            if brow_mask > 0.25 {
                painted = true;
            }
        }
    }

    // 4. Natural lips & mouth crease below eye line.
    let mouth_z = eye_z - 0.036 * h;
    let mouth_rx = 0.76 * eye_x;
    let mouth_rz = 0.42 * rz;
    let mu = dx_abs / mouth_rx;
    if mu < 1.15 {
        let cupid_bow = 0.16 * mouth_rz * (1.0 - (mu * 2.4).min(1.0));
        let mz = pos[2] - (mouth_z + if pos[2] > mouth_z { cupid_bow } else { 0.0 });
        let lip_d = mu.hypot(mz / mouth_rz);
        let lip_mask = (1.0 - smoothstep(0.75, 1.02, lip_d)) * front_fade * 0.82;
        if lip_mask > 1e-4 {
            let crease = (1.0 - smoothstep(0.0, mouth_rz * 0.30, (pos[2] - mouth_z).abs()))
                * (1.0 - smoothstep(0.75, 1.0, mu));
            let lip_col = scale_rgb(face.lip_color, 1.0 - 0.34 * crease);
            let lip_sample = PbrSample {
                albedo: lip_col,
                roughness: 0.38 + 0.12 * crease,
                metallic: 0.0,
                ao_mul: 1.0 - 0.28 * crease,
                height: sample.height + 0.04 * (1.0 - crease) - 0.07 * crease,
            };
            *sample = sample.lerp(lip_sample, lip_mask);
            if lip_mask > 0.25 {
                painted = true;
            }
        }
    }

    painted
}

fn apply_wolf_facial_overlay(
    sample: &mut PbrSample,
    pos: [f64; 3],
    n: [f64; 3],
    face: &PreparedFaceOverlay,
    bounds: &CharacterBounds,
    seed: u32,
) -> bool {
    let mut painted = false;
    let h = bounds.height;
    let dx_abs = (pos[0] - bounds.head_center_x).abs();

    // 1. Dark wet nose tip at the front-most snout (+Y max).
    let snout_dist_y = bounds.max[1] - pos[1];
    if snout_dist_y < 0.065 * bounds.span_y && dx_abs < 0.08 * h {
        let nose_r = (snout_dist_y / (0.055 * bounds.span_y)).hypot(dx_abs / (0.055 * h));
        let nose_mask = 1.0 - smoothstep(0.65, 1.02, nose_r);
        if nose_mask > 1e-4 {
            let p_norm = scale64(sub64(pos, bounds.min), bounds.inv_height);
            let pebble = noise3(scale64(p_norm, 95.0), seed.wrapping_add(277));
            let nose_sample = PbrSample {
                albedo: scale_rgb([0.07, 0.065, 0.07], 0.85 + 0.25 * pebble),
                roughness: 0.18,
                metallic: 0.0,
                ao_mul: 0.92,
                height: 0.06 * pebble,
            };
            *sample = sample.lerp(nose_sample, nose_mask);
            if nose_mask > 0.25 {
                painted = true;
            }
        }
    }

    // 2. Symmetric amber wolf eyes on upper +Y cranium behind snout tip.
    if n[1] > 0.12
        && pos[1] > bounds.wolf_eye_y_min
        && pos[1] < bounds.max[1] - 0.055 * bounds.span_y
    {
        let eye_x = bounds.wolf_eye_x;
        let eye_z = bounds.wolf_eye_z;
        let rx = (0.38 * eye_x).max(0.018 * h);
        let rz = (0.28 * eye_x).max(0.014 * h);
        let ex = dx_abs - eye_x;
        let ez = pos[2] - eye_z;
        let d_eye = (ex / rx).hypot(ez / rz);
        let front_fade = smoothstep(0.12, 0.32, n[1]);

        let rim = (1.0 - smoothstep(0.85, 1.25, d_eye)) * front_fade;
        if rim > 1e-4 {
            sample.albedo = lerp_rgb(sample.albedo, [0.06, 0.06, 0.07], rim * 0.75);
            sample.ao_mul *= 1.0 - 0.25 * rim;
        }

        let eye_mask = (1.0 - smoothstep(0.75, 0.96, d_eye)) * front_fade;
        if eye_mask > 1e-4 {
            let pupil = 1.0 - smoothstep(0.28, 0.44, d_eye);
            let eye_col = lerp_rgb(face.iris_color, [0.03, 0.03, 0.04], pupil);
            let eye_sample = PbrSample {
                albedo: eye_col,
                roughness: 0.08,
                metallic: 0.0,
                ao_mul: 1.0,
                height: 0.06 * (1.0 - d_eye.min(1.0)),
            };
            *sample = sample.lerp(eye_sample, eye_mask);
            if eye_mask > 0.25 {
                painted = true;
            }
        }
    }

    painted
}

#[inline]
fn eval_facial_height_delta(
    pos: [f64; 3],
    n: [f64; 3],
    role_flags: u8,
    face: &PreparedFaceOverlay,
    bounds: &CharacterBounds,
) -> f64 {
    if !face.enabled || face.is_wolf {
        return 0.0;
    }
    let z_frac = (pos[2] - bounds.min[2]) * bounds.inv_height;
    if bounds.has_head_role {
        if (role_flags & ROLE_FLAG_HEAD) == 0 {
            return 0.0;
        }
    } else if z_frac < bounds.head_z_min_frac - 0.02 {
        return 0.0;
    }
    if n[1] <= 0.18 || pos[1] <= bounds.head_center_y {
        return 0.0;
    }
    let front_fade = smoothstep(0.18, 0.38, n[1]);
    let h = bounds.height;
    let dx_abs = (pos[0] - bounds.head_center_x).abs();
    let eye_x = face.eye_half_spacing_frac * h;
    let eye_z = bounds.min[2] + face.eye_z_frac * h;
    let rx = (0.44 * eye_x).max(0.010 * h);
    let rz = (0.31 * eye_x).max(0.0072 * h);

    let mut delta = 0.0_f64;
    let ex = dx_abs - eye_x;
    let brow_u = ex / (rx * 1.25);
    if brow_u.abs() < 1.15 {
        let brow_center_z = eye_z + 1.52 * rz - 0.28 * rz * brow_u * brow_u;
        let brow_dz = (pos[2] - brow_center_z).abs();
        let brow_thick = 0.30 * rz * (1.0 - 0.35 * brow_u * brow_u).max(0.35);
        let brow_mask = (1.0 - smoothstep(0.82, 1.08, brow_u.abs()))
            * (1.0 - smoothstep(brow_thick * 0.55, brow_thick * 1.15, brow_dz))
            * front_fade;
        delta += 0.08 * brow_mask;
    }
    let mouth_z = eye_z - 0.036 * h;
    let mouth_rx = 0.76 * eye_x;
    let mouth_rz = 0.42 * rz;
    let mu = dx_abs / mouth_rx;
    if mu < 1.15 {
        let crease = (1.0 - smoothstep(0.0, mouth_rz * 0.30, (pos[2] - mouth_z).abs()))
            * (1.0 - smoothstep(0.75, 1.0, mu))
            * front_fade;
        delta -= 0.07 * crease;
    }
    delta
}

// ============================================================================
// 9. Gutter Dilation & Deterministic PNG Encoding (Matching `synth.rs`)
// ============================================================================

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

// ============================================================================
// 10. Main Entry Point (`synthesize_character_pbr`)
// ============================================================================

/// Synthesize a deterministic, seamless multi-zone PBR texture bundle (`albedo`,
/// `metallic-roughness`, OpenGL tangent-space `normal`, and `ao`) for a UV-unwrapped
/// character mesh.
pub fn synthesize_character_pbr(
    mesh: &PolyMesh,
    spec: &CharacterPaintSpec,
) -> Result<CharacterPaintResult, ModelError> {
    synthesize_character_pbr_with_workers(mesh, spec, worker_count())
}

fn synthesize_character_pbr_with_workers(
    mesh: &PolyMesh,
    spec: &CharacterPaintSpec,
    workers: usize,
) -> Result<CharacterPaintResult, ModelError> {
    validate_spec(spec)?;
    if mesh.faces.is_empty() || mesh.vertices.is_empty() {
        return Err(invalid("character_paint requires a nonempty mesh"));
    }
    let triangulation = crate::validation::validated_topology_triangulation(mesh)?;

    // Validate UV0 presence early with a clear remediation hint.
    for face in mesh.faces.values() {
        if face.corner_uvs.len() != face.vertices.len()
            || face.corner_uvs.iter().flatten().any(|c| !c.is_finite())
        {
            return Err(invalid(
                "character_paint requires valid UV0 coordinates (run unwrap_and_pack_uvs first)",
            ));
        }
    }

    let tri_count = triangulation.mesh.triangles.len();
    if tri_count == 0 {
        return Err(invalid("character_paint requires a triangulatable mesh"));
    }

    let (vertex_normals, vertex_curvatures) = compute_smooth_normals_and_curvature(&triangulation);
    let roles = normalized_roles(&spec.role_faces);
    let head_faces = union_roles(&roles, &["head", "face"]);
    let arm_hand_faces = union_roles(
        &roles,
        &["arm_l", "arm_r", "arms", "hand_l", "hand_r", "hands"],
    );

    let bounds = compute_character_bounds(mesh, &triangulation.mesh.positions, &head_faces);
    let zones = build_preset_zones(spec, &roles);
    let face_overlay = prepare_face_overlay(spec, &bounds);
    let belt_overlay = prepare_belt_overlay(spec);
    let seed32 = seed64_to_u32(spec.seed);

    let resolution = spec.resolution.clamp(32, 1024);
    let res = resolution as usize;
    let res_f = f64::from(resolution);
    let res_i = res as i64;
    let total_texels = res * res;

    let workers = workers.clamp(1, 16);
    // Small L1-resident row bands balance uneven UV atlas density across workers via work-stealing.
    let rows_per_band = if workers <= 1 {
        res
    } else if res <= 256 {
        4usize.min(res)
    } else {
        8usize.min(res)
    };
    let band_count = res.div_ceil(rows_per_band);
    let texel_coords: Vec<f64> = (0..res).map(|i| (i as f64 + 0.5) / res_f).collect();

    let bump_strength = f64::from(spec.bump_strength);
    let eps_norm = 0.004_f64;
    let eps_world = eps_norm * bounds.height;
    let inv_two_eps = 1.0 / (2.0 * eps_norm);

    // Pre-index per-face zone bitmasks & role flags in O(sum of role sizes) instead of
    // O(tri_count * zones * log(F)) BTreeSet lookups.
    let mut face_masks_map: crate::fast_hash::FastHashMap<FaceId, u64> =
        crate::fast_hash::map_with_capacity(mesh.faces.len());
    let mut face_role_map: crate::fast_hash::FastHashMap<FaceId, u8> =
        crate::fast_hash::map_with_capacity(head_faces.len() + arm_hand_faces.len());
    for &fid in &head_faces {
        *face_role_map.entry(fid).or_insert(0) |= ROLE_FLAG_HEAD;
    }
    for &fid in &arm_hand_faces {
        *face_role_map.entry(fid).or_insert(0) |= ROLE_FLAG_ARM_OR_HAND;
    }
    for (zi, zone) in zones.iter().enumerate() {
        if zi >= 64 {
            break;
        }
        let bit = 1u64 << zi;
        match &zone.target {
            PreparedTarget::Faces(faces) | PreparedTarget::FacesAndHeight { faces, .. } => {
                for &fid in faces {
                    *face_masks_map.entry(fid).or_insert(0) |= bit;
                }
            }
            _ => {}
        }
    }
    let has_overflow_zones = zones.len() > 64;
    let mut always_all_mask = 0u64;
    let mut pure_face_mask = 0u64;
    let mut height_zone_indices: Vec<(usize, f64, f64, f64, bool)> = Vec::new();
    for (zi, zone) in zones.iter().enumerate().take(64) {
        match &zone.target {
            PreparedTarget::All => always_all_mask |= 1u64 << zi,
            PreparedTarget::Faces(_) => pure_face_mask |= 1u64 << zi,
            PreparedTarget::HeightBand {
                z_min,
                z_max,
                blend,
            } => height_zone_indices.push((zi, *z_min, *z_max, 0.5 * blend + 1e-5, false)),
            PreparedTarget::FacesAndHeight {
                z_min,
                z_max,
                blend,
                ..
            } => height_zone_indices.push((zi, *z_min, *z_max, 0.5 * blend + 1e-5, true)),
        }
    }

    let belt_x_lim = 0.19 * bounds.height + eps_world + 1e-6;
    let belt_z_lim = belt_overlay.half_width_frac * 2.2 + eps_norm + 1e-6;
    let wolf_face_y_min = bounds
        .wolf_eye_y_min
        .min(bounds.max[1] - 0.065 * bounds.span_y)
        - 1e-6;

    // Build per-triangle UV rasterization & pre-matched face-zone metadata.
    let mut raster_tris = Vec::with_capacity(tri_count);
    let mut tri_data = Vec::with_capacity(tri_count);
    let mut overflow_rules: Vec<u16> = Vec::new();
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

        let (basis_u, _) = orthonormal_basis(n_g);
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

        let fid = triangulation.triangle_faces[ti];
        let tri_z_lo_raw = (p0[2].min(p1[2]).min(p2[2]) - bounds.min[2]) * bounds.inv_height;
        let tri_z_hi_raw = (p0[2].max(p1[2]).max(p2[2]) - bounds.min[2]) * bounds.inv_height;
        let tri_z_lo = tri_z_lo_raw.clamp(0.0, 1.0);
        let tri_z_hi = tri_z_hi_raw.clamp(0.0, 1.0);
        let face_zone_mask = face_masks_map.get(&fid).copied().unwrap_or(0);
        let opaque_mask = always_all_mask | (face_zone_mask & pure_face_mask);
        let mut active_zone_mask = opaque_mask;
        for &(zi, z_min, z_max, half, needs_face) in &height_zone_indices {
            if (!needs_face || (face_zone_mask & (1u64 << zi)) != 0)
                && tri_z_hi >= z_min - half
                && tri_z_lo <= z_max + half
            {
                active_zone_mask |= 1u64 << zi;
            }
        }
        let single_opaque_zone =
            if !has_overflow_zones && opaque_mask != 0 && (active_zone_mask & !opaque_mask) == 0 {
                (63 - opaque_mask.leading_zeros()) as u16
            } else {
                u16::MAX
            };

        let overflow_start = overflow_rules.len() as u32;
        let mut overflow_len = 0u16;
        if has_overflow_zones {
            for (zi, zone) in zones.iter().enumerate().skip(64) {
                let matched = match &zone.target {
                    PreparedTarget::Faces(faces) | PreparedTarget::FacesAndHeight { faces, .. } => {
                        faces.contains(&fid)
                    }
                    _ => false,
                };
                if matched && zi <= u16::MAX as usize {
                    overflow_rules.push(zi as u16);
                    overflow_len = overflow_len.saturating_add(1);
                }
            }
        }

        let role_flags = face_role_map.get(&fid).copied().unwrap_or(0);
        let ns0 = vertex_normals[idx0];
        let ns1 = vertex_normals[idx1];
        let ns2 = vertex_normals[idx2];

        let mut overlay_flags = 0u8;
        if belt_overlay.enabled && (role_flags & ROLE_FLAG_ARM_OR_HAND) == 0 {
            let tri_x_min = p0[0].min(p1[0]).min(p2[0]);
            let tri_x_max = p0[0].max(p1[0]).max(p2[0]);
            if tri_x_max >= bounds.center[0] - belt_x_lim
                && tri_x_min <= bounds.center[0] + belt_x_lim
                && tri_z_hi_raw >= belt_overlay.z_frac - belt_z_lim
                && tri_z_lo_raw <= belt_overlay.z_frac + belt_z_lim
            {
                overlay_flags |= OVL_BELT_POSSIBLE;
            }
        }
        if face_overlay.enabled {
            let tri_y_max = p0[1].max(p1[1]).max(p2[1]);
            let possible = if face_overlay.is_wolf {
                tri_y_max > wolf_face_y_min
            } else {
                let ns_max_y = ns0[1].max(ns1[1]).max(ns2[1]).max(n_g[1]);
                (!bounds.has_head_role || (role_flags & ROLE_FLAG_HEAD) != 0)
                    && tri_y_max > bounds.head_center_y - eps_world - 1e-6
                    && (bounds.has_head_role
                        || tri_z_hi >= bounds.head_z_min_frac - 0.02 - eps_norm - 1e-6)
                    && ns_max_y > 0.0
            };
            if possible {
                overlay_flags |= OVL_FACE_POSSIBLE;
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
        tri_data.push(PaintTriData {
            p0,
            p1,
            p2,
            n_g,
            ns0,
            ns1,
            ns2,
            c: [
                vertex_curvatures[idx0],
                vertex_curvatures[idx1],
                vertex_curvatures[idx2],
            ],
            tri_t,
            tri_sign,
            face_zone_mask,
            active_zone_mask,
            overflow_start,
            overflow_len,
            single_opaque_zone,
            role_flags,
            overlay_flags,
        });

        let band_lo = y_min / rows_per_band;
        let band_hi = y_max / rows_per_band;
        for bin in &mut band_bins[band_lo..=band_hi] {
            bin.push(slot);
        }
    }

    if raster_tris.is_empty() {
        return Err(invalid(
            "character_paint requires non-degenerate UV0 coordinates (run unwrap_and_pack_uvs first)",
        ));
    }

    let mut filled = vec![0u8; total_texels];
    let mut albedo_buf = vec![0u8; total_texels * 3];
    let mut mr_buf = vec![0u8; total_texels * 3];
    let mut norm_buf = vec![0u8; total_texels * 3];
    let mut ao_buf = vec![0u8; total_texels * 3];
    let mut row_sums = vec![[0.0_f64; 3]; res];

    struct WorkerStats {
        texels: usize,
        facial_painted: bool,
        zones_hit_mask: u64,
        zones_hit: Vec<bool>,
    }

    let num_zones = zones.len();

    let raster_tris_ref = raster_tris.as_slice();
    let tri_data_ref = tri_data.as_slice();
    let overflow_ref = overflow_rules.as_slice();
    let zones_ref = zones.as_slice();
    let texel_coords_ref = texel_coords.as_slice();
    let band_texels = rows_per_band * res;
    let band_bytes = band_texels * 3;

    #[inline]
    fn zone_matches_face(td: &PaintTriData, overflow: &[u16], zi: usize) -> bool {
        if zi < 64 {
            (td.face_zone_mask & (1u64 << zi)) != 0
        } else {
            let start = td.overflow_start as usize;
            let end = start + td.overflow_len as usize;
            overflow[start..end].contains(&(zi as u16))
        }
    }

    #[allow(clippy::too_many_arguments)]
    let process_band = |y_start: usize,
                        band_tris: &[u32],
                        filled_slice: &mut [u8],
                        sums_chunk: &mut [[f64; 3]],
                        albedo_slice: &mut [u8],
                        mr_slice: &mut [u8],
                        norm_slice: &mut [u8],
                        ao_slice: &mut [u8],
                        band_hits: &mut [TexelHit],
                        stats: &mut WorkerStats| {
        let band_rows = sums_chunk.len();
        let y_end = y_start + band_rows;
        let hit_len_cur = band_rows * res;
        band_hits[..hit_len_cur].fill(TexelHit::EMPTY);
        let mut band_rasterized = 0usize;

        for &slot in band_tris {
            let rt = &raster_tris_ref[slot as usize];
            let y_lo = rt.y_min.max(y_start);
            let y_hi = rt.y_max.min(y_end - 1);
            for y in y_lo..=y_hi {
                let pv = texel_coords_ref[y];
                let dv = pv - rt.uv0[1];
                let dv_du2 = dv * rt.du2;
                let du1_dv = rt.du1 * dv;
                let local_row = (y - y_start) * res;
                let mut entered = false;
                for (x, &pu) in texel_coords_ref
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

        let mut facial_painted = stats.facial_painted;
        let mut zones_hit_mask = stats.zones_hit_mask;

        for (local_y, row_sum_slot) in sums_chunk.iter_mut().enumerate() {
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

                let td = &tri_data_ref[hit.tri as usize];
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
                let curv = (b0 * td.c[0] + b1 * td.c[1] + b2 * td.c[2]).clamp(0.0, 1.0);

                // Precompute FD neighbor points when bump mapping is active so single-opaque-zone
                // texels share 3D noise cell gradient hashes across all 5 points in one pass.
                let fd_pts: Option<[[f64; 3]; 4]> = if bump_strength > 0.0 {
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
                    Some([
                        add64(pos, dt),
                        sub64(pos, dt),
                        add64(pos, db),
                        sub64(pos, db),
                    ])
                } else {
                    None
                };

                let mut sample;
                let mut base_fd_h = [0.0_f64; 4];

                if td.single_opaque_zone != u16::MAX {
                    zones_hit_mask |= td.active_zone_mask;
                    let mat = &zones_ref[td.single_opaque_zone as usize].material;
                    if let Some(fd) = fd_pts {
                        let (s, fh) = eval_zone_material_with_fd_heights(
                            mat,
                            [pos, fd[0], fd[1], fd[2], fd[3]],
                            n_s,
                            curv,
                            &bounds,
                            seed32,
                        );
                        sample = s;
                        base_fd_h = fh;
                    } else {
                        sample = eval_zone_material(mat, pos, n_s, curv, &bounds, seed32);
                    }
                } else {
                    let z_frac = ((pos[2] - bounds.min[2]) * bounds.inv_height).clamp(0.0, 1.0);
                    sample = PbrSample {
                        albedo: [0.62, 0.60, 0.58],
                        roughness: 0.65,
                        metallic: 0.0,
                        ao_mul: 1.0,
                        height: 0.0,
                    };
                    let mut dominant_zone: Option<usize> = None;

                    if zones_ref.len() <= 64 {
                        let mut stack_hits = [(0usize, 0.0_f64); 16];
                        let mut hit_len = 0usize;
                        let mut extra_hits: Vec<(usize, f64)> = Vec::new();
                        let mut last_opaque_pos: Option<usize> = None;
                        let mut mask = td.active_zone_mask;
                        while mask != 0 {
                            let zi = mask.trailing_zeros() as usize;
                            mask &= mask - 1;
                            let zone = &zones_ref[zi];
                            let weight = match &zone.target {
                                PreparedTarget::All | PreparedTarget::Faces(_) => 1.0,
                                PreparedTarget::HeightBand {
                                    z_min,
                                    z_max,
                                    blend,
                                }
                                | PreparedTarget::FacesAndHeight {
                                    z_min,
                                    z_max,
                                    blend,
                                    ..
                                } => height_band_weight(z_frac, *z_min, *z_max, *blend),
                            };
                            if weight <= 1e-4 {
                                continue;
                            }
                            if weight > 0.25 {
                                dominant_zone = Some(zi);
                                zones_hit_mask |= 1u64 << zi;
                            }
                            let pos_idx = if extra_hits.is_empty() && hit_len < stack_hits.len() {
                                stack_hits[hit_len] = (zi, weight);
                                let idx = hit_len;
                                hit_len += 1;
                                idx
                            } else {
                                if extra_hits.is_empty() {
                                    extra_hits.extend_from_slice(&stack_hits[..hit_len]);
                                }
                                let idx = extra_hits.len();
                                extra_hits.push((zi, weight));
                                idx
                            };
                            if weight >= 0.999 {
                                last_opaque_pos = Some(pos_idx);
                            }
                        }
                        let hits_slice: &[(usize, f64)] = if extra_hits.is_empty() {
                            &stack_hits[..hit_len]
                        } else {
                            &extra_hits
                        };
                        if !hits_slice.is_empty() {
                            let start = last_opaque_pos.unwrap_or(0);
                            let eval_slice = &hits_slice[start..];
                            if let (Some(fd), &[(only_zi, _)]) = (fd_pts, eval_slice)
                                && dominant_zone == Some(only_zi)
                            {
                                let (s, fh) = eval_zone_material_with_fd_heights(
                                    &zones_ref[only_zi].material,
                                    [pos, fd[0], fd[1], fd[2], fd[3]],
                                    n_s,
                                    curv,
                                    &bounds,
                                    seed32,
                                );
                                sample = s;
                                base_fd_h = fh;
                            } else {
                                let mut has_base = false;
                                for &(zi, weight) in eval_slice {
                                    let z_sample = eval_zone_material(
                                        &zones_ref[zi].material,
                                        pos,
                                        n_s,
                                        curv,
                                        &bounds,
                                        seed32,
                                    );
                                    if !has_base || weight >= 0.999 {
                                        sample = z_sample;
                                        has_base = true;
                                    } else {
                                        sample = sample.lerp(z_sample, weight);
                                    }
                                }
                                if let (Some(fd), Some(dom_zi)) = (fd_pts, dominant_zone) {
                                    base_fd_h = eval_zone_material_height_4(
                                        &zones_ref[dom_zi].material,
                                        fd,
                                        n_s,
                                        &bounds,
                                        seed32,
                                    );
                                }
                            }
                        }
                    } else {
                        let mut active_hits: Vec<(usize, f64)> = Vec::with_capacity(8);
                        let mut last_opaque_pos: Option<usize> = None;
                        for (zi, zone) in zones_ref.iter().enumerate() {
                            let weight = match &zone.target {
                                PreparedTarget::All => 1.0,
                                PreparedTarget::HeightBand {
                                    z_min,
                                    z_max,
                                    blend,
                                } => height_band_weight(z_frac, *z_min, *z_max, *blend),
                                PreparedTarget::Faces(_) => {
                                    if zone_matches_face(td, overflow_ref, zi) {
                                        1.0
                                    } else {
                                        0.0
                                    }
                                }
                                PreparedTarget::FacesAndHeight {
                                    z_min,
                                    z_max,
                                    blend,
                                    ..
                                } => {
                                    if zone_matches_face(td, overflow_ref, zi) {
                                        height_band_weight(z_frac, *z_min, *z_max, *blend)
                                    } else {
                                        0.0
                                    }
                                }
                            };
                            if weight <= 1e-4 {
                                continue;
                            }
                            if weight > 0.25 {
                                dominant_zone = Some(zi);
                                stats.zones_hit[zi] = true;
                            }
                            let idx = active_hits.len();
                            active_hits.push((zi, weight));
                            if weight >= 0.999 {
                                last_opaque_pos = Some(idx);
                            }
                        }
                        if !active_hits.is_empty() {
                            let start = last_opaque_pos.unwrap_or(0);
                            let mut has_base = false;
                            for &(zi, weight) in &active_hits[start..] {
                                let z_sample = eval_zone_material(
                                    &zones_ref[zi].material,
                                    pos,
                                    n_s,
                                    curv,
                                    &bounds,
                                    seed32,
                                );
                                if !has_base || weight >= 0.999 {
                                    sample = z_sample;
                                    has_base = true;
                                } else {
                                    sample = sample.lerp(z_sample, weight);
                                }
                            }
                        }
                        if let (Some(fd), Some(dom_zi)) = (fd_pts, dominant_zone) {
                            base_fd_h = eval_zone_material_height_4(
                                &zones_ref[dom_zi].material,
                                fd,
                                n_s,
                                &bounds,
                                seed32,
                            );
                        }
                    }
                }

                // Layer belt + metallic buckle (triangle-culled).
                if (td.overlay_flags & OVL_BELT_POSSIBLE) != 0 {
                    apply_belt_overlay(
                        &mut sample,
                        pos,
                        n_s,
                        td.role_flags,
                        &belt_overlay,
                        &bounds,
                        seed32,
                    );
                }

                // Layer facial features or wolf snout/eyes (triangle-culled).
                if (td.overlay_flags & OVL_FACE_POSSIBLE) != 0
                    && apply_facial_overlay(
                        &mut sample,
                        pos,
                        n_s,
                        td.role_flags,
                        &face_overlay,
                        &bounds,
                        seed32,
                    )
                {
                    facial_painted = true;
                }

                // Geometry-derived crevice + hemisphere underside AO combined with micro-material AO.
                let crevice_ao = 1.0 - smoothstep(0.48, 0.16, curv) * 0.34;
                let bounce_ao = 0.86 + 0.14 * (0.5 + 0.5 * n_s[2]);
                let ao = (crevice_ao * bounce_ao * sample.ao_mul).clamp(0.18, 1.0);

                // Tangent-space normal perturbation via central finite differences along (T, B).
                let ts_n = if let Some(fd) = fd_pts {
                    let need_belt_h = (td.overlay_flags & OVL_BELT_POSSIBLE) != 0
                        && (pos[0] - bounds.center[0]).abs() <= 0.19 * bounds.height + eps_world
                        && ((pos[2] - bounds.min[2]) * bounds.inv_height - belt_overlay.z_frac)
                            .abs()
                            <= belt_overlay.half_width_frac * 1.6 + eps_norm;
                    let need_face_h = (td.overlay_flags & OVL_FACE_POSSIBLE) != 0
                        && !face_overlay.is_wolf
                        && n_s[1] > 0.18
                        && pos[1] > bounds.head_center_y - eps_world
                        && (bounds.has_head_role
                            || ((pos[2] - bounds.min[2]) * bounds.inv_height).clamp(0.0, 1.0)
                                >= bounds.head_z_min_frac - 0.02 - eps_norm);

                    let [mut h_tp, mut h_tm, mut h_bp, mut h_bm] = base_fd_h;
                    if need_belt_h {
                        h_tp += eval_belt_height_delta(
                            fd[0],
                            n_s,
                            td.role_flags,
                            &belt_overlay,
                            &bounds,
                        );
                        h_tm += eval_belt_height_delta(
                            fd[1],
                            n_s,
                            td.role_flags,
                            &belt_overlay,
                            &bounds,
                        );
                        h_bp += eval_belt_height_delta(
                            fd[2],
                            n_s,
                            td.role_flags,
                            &belt_overlay,
                            &bounds,
                        );
                        h_bm += eval_belt_height_delta(
                            fd[3],
                            n_s,
                            td.role_flags,
                            &belt_overlay,
                            &bounds,
                        );
                    }
                    if need_face_h {
                        h_tp += eval_facial_height_delta(
                            fd[0],
                            n_s,
                            td.role_flags,
                            &face_overlay,
                            &bounds,
                        );
                        h_tm += eval_facial_height_delta(
                            fd[1],
                            n_s,
                            td.role_flags,
                            &face_overlay,
                            &bounds,
                        );
                        h_bp += eval_facial_height_delta(
                            fd[2],
                            n_s,
                            td.role_flags,
                            &face_overlay,
                            &bounds,
                        );
                        h_bm += eval_facial_height_delta(
                            fd[3],
                            n_s,
                            td.role_flags,
                            &face_overlay,
                            &bounds,
                        );
                    }
                    let dh_dt = (h_tp - h_tm) * inv_two_eps;
                    let dh_db = (h_bp - h_bm) * inv_two_eps;
                    normalize64([-dh_dt * bump_strength, -dh_db * bump_strength, 1.0])
                        .unwrap_or([0.0, 0.0, 1.0])
                } else {
                    [0.0, 0.0, 1.0]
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

                // OpenGL tangent-space normal map.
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

        stats.texels += band_rasterized;
        stats.facial_painted = facial_painted;
        stats.zones_hit_mask = zones_hit_mask;
    };

    let worker_stats_list: Vec<WorkerStats> = if workers <= 1 || band_count <= 1 {
        let mut stats = WorkerStats {
            texels: 0,
            facial_painted: false,
            zones_hit_mask: 0,
            zones_hit: if has_overflow_zones {
                vec![false; num_zones]
            } else {
                Vec::new()
            },
        };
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
            &mut stats,
        );
        vec![stats]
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
        // Reverse so `pop()` hands out bands in ascending Y order (cache-friendly prefetch).
        tasks.reverse();
        let active_workers = workers.min(tasks.len()).max(1);
        let queue = std::sync::Mutex::new(tasks);
        let queue_ref = &queue;
        let process_band_ref = &process_band;

        let run_worker = || -> WorkerStats {
            let mut stats = WorkerStats {
                texels: 0,
                facial_painted: false,
                zones_hit_mask: 0,
                zones_hit: if has_overflow_zones {
                    vec![false; num_zones]
                } else {
                    Vec::new()
                },
            };
            let mut band_hits = vec![TexelHit::EMPTY; band_texels];
            loop {
                let next_task = queue_ref.lock().expect("band work queue poisoned").pop();
                let Some(task) = next_task else {
                    break;
                };
                process_band_ref(
                    task.y_start,
                    task.band_tris,
                    task.filled_slice,
                    task.sums_chunk,
                    task.albedo_slice,
                    task.mr_slice,
                    task.norm_slice,
                    task.ao_slice,
                    &mut band_hits,
                    &mut stats,
                );
            }
            stats
        };

        std::thread::scope(|scope| {
            let handles: Vec<_> = (1..active_workers)
                .map(|_| scope.spawn(run_worker))
                .collect();
            let mut all_stats = Vec::with_capacity(active_workers);
            all_stats.push(run_worker());
            for h in handles {
                all_stats.push(h.join().expect("character_paint worker panicked"));
            }
            all_stats
        })
    };

    let mut rasterized_texels = 0usize;
    let mut facial_features_painted = false;
    let mut any_zone_mask = 0u64;
    let mut any_zone_hit = if has_overflow_zones {
        vec![false; num_zones]
    } else {
        Vec::new()
    };
    for st in &worker_stats_list {
        rasterized_texels += st.texels;
        facial_features_painted |= st.facial_painted;
        any_zone_mask |= st.zones_hit_mask;
        if has_overflow_zones {
            for (dst, &src) in any_zone_hit.iter_mut().zip(st.zones_hit.iter()) {
                *dst |= src;
            }
        }
    }

    if rasterized_texels == 0 {
        return Err(invalid(
            "character_paint requires non-degenerate UV0 coverage (run unwrap_and_pack_uvs first)",
        ));
    }

    let zones_painted = if has_overflow_zones {
        any_zone_hit.into_iter().filter(|&hit| hit).count()
    } else {
        any_zone_mask.count_ones() as usize
    };

    let mut ao_sum = 0.0_f64;
    let mut roughness_sum = 0.0_f64;
    let mut metallic_sum = 0.0_f64;
    for [r_ao, r_rough, r_metal] in row_sums {
        ao_sum += r_ao;
        roughness_sum += r_rough;
        metallic_sum += r_metal;
    }

    // 4-pixel iterative gutter dilation eliminates UV seam bleeding.
    dilate_four_maps(
        res,
        4,
        workers,
        &mut filled,
        [&mut albedo_buf, &mut mr_buf, &mut norm_buf, &mut ao_buf],
    );

    let (albedo_png, mr_png, normal_png, ao_png) = if workers > 1 {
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
            encode_rgb_png(resolution, &albedo_buf)?,
            encode_rgb_png(resolution, &mr_buf)?,
            encode_rgb_png(resolution, &norm_buf)?,
            encode_rgb_png(resolution, &ao_buf)?,
        )
    };

    let prefix = if spec.material_name.trim().is_empty() {
        "character_pbr"
    } else {
        spec.material_name.trim()
    };
    let albedo_uri = format!("{prefix}_albedo.png");
    let mr_uri = format!("{prefix}_mr.png");
    let normal_uri = format!("{prefix}_normal.png");
    let ao_uri = format!("{prefix}_ao.png");

    let material = Material {
        name: Some(prefix.to_string()),
        base_color: [1.0, 1.0, 1.0, 1.0],
        metallic: 1.0,
        roughness: 1.0,
        double_sided: false,
        alpha_mode: None,
        alpha_cutoff: 0.5,
        base_color_texture: Some(TextureReference {
            uri: albedo_uri.clone(),
            tex_coord: 0,
        }),
        metallic_roughness_texture: Some(TextureReference {
            uri: mr_uri.clone(),
            tex_coord: 0,
        }),
        normal_texture: Some(TextureReference {
            uri: normal_uri.clone(),
            tex_coord: 0,
        }),
        emissive_factor: [0.0; 3],
        normal_scale: Some(1.0),
        occlusion_texture: Some(TextureReference {
            uri: ao_uri.clone(),
            tex_coord: 0,
        }),
        occlusion_strength: Some(1.0),
    };

    let mut embedded_textures = EmbeddedTextures::new();
    embedded_textures.insert(albedo_uri, albedo_png);
    embedded_textures.insert(mr_uri, mr_png);
    embedded_textures.insert(normal_uri, normal_png);
    embedded_textures.insert(ao_uri, ao_png);

    let denom = rasterized_texels as f64;
    Ok(CharacterPaintResult {
        material,
        embedded_textures,
        resolution,
        coverage_ratio: (denom / total_texels as f64) as f32,
        zones_painted,
        facial_features_painted,
        mean_roughness: (roughness_sum / denom) as f32,
        mean_metallic: (metallic_sum / denom) as f32,
        mean_ao: (ao_sum / denom) as f32,
    })
}

// ============================================================================
// 11. Unit Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::character_base::{
        CharacterArchetype, CharacterBaseOptions, build_character_base,
    };
    use crate::game::export::{AssetBundle, Options, glb_bundle, validate_embedded_textures};
    use crate::game::uv::{SmartUvOptions, smart_unwrap_and_pack};
    use serde_json::json;

    const PNG_SIG: &[u8; 8] = b"\x89PNG\r\n\x1a\n";

    fn decode_rgb_png(bytes: &[u8]) -> Vec<u8> {
        let decoder = png::Decoder::new(std::io::Cursor::new(bytes));
        let mut reader = decoder.read_info().unwrap();
        let mut buf = vec![0u8; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut buf).unwrap();
        buf.truncate(info.buffer_size());
        buf
    }

    fn unwrapped_character(
        archetype: CharacterArchetype,
    ) -> (PolyMesh, BTreeMap<String, Vec<FaceId>>) {
        let opts = CharacterBaseOptions::for_archetype(archetype);
        let mut res = build_character_base(&opts).unwrap();
        let all_faces: Vec<FaceId> = res.mesh.faces.keys().copied().collect();
        let uv_opts = SmartUvOptions {
            angle_limit_deg: 75.0,
            margin: 0.002,
            ..SmartUvOptions::default()
        };
        smart_unwrap_and_pack(&mut res.mesh, &all_faces, &uv_opts).unwrap();
        (res.mesh, res.role_faces)
    }

    #[test]
    fn frontier_ranger_paints_distinct_zones_facial_features_and_is_bit_exact() {
        let (mesh, role_faces) = unwrapped_character(CharacterArchetype::Heroic);
        let spec = CharacterPaintSpec {
            preset: CharacterPaintPreset::FrontierRanger,
            material_name: "ranger_pbr".into(),
            resolution: 256,
            seed: 42,
            role_faces,
            ..CharacterPaintSpec::default()
        };

        let t0 = std::time::Instant::now();
        let res = synthesize_character_pbr(&mesh, &spec).unwrap();
        let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;

        let res_again = synthesize_character_pbr(&mesh, &spec).unwrap();
        assert_eq!(
            res, res_again,
            "FrontierRanger character painting must be bit-exact deterministic"
        );
        let res_single = synthesize_character_pbr_with_workers(&mesh, &spec, 1).unwrap();
        assert_eq!(
            res, res_single,
            "multi-core character painting must match single-threaded output bit-exact"
        );

        assert_eq!(res.resolution, 256);
        assert!(
            res.coverage_ratio > 0.25 && res.coverage_ratio <= 1.0,
            "expected coverage_ratio > 0.25, got {}",
            res.coverage_ratio
        );
        assert!(
            res.facial_features_painted,
            "expected facial features (eyes/brows/lips) to be painted on Heroic biped"
        );
        assert!(
            res.zones_painted >= 4,
            "expected at least 4 distinct zones painted, got {}",
            res.zones_painted
        );
        assert!(res.mean_ao > 0.4 && res.mean_ao <= 1.0);
        assert!(res.mean_roughness > 0.3 && res.mean_roughness <= 1.0);
        assert!(res.mean_metallic >= 0.0 && res.mean_metallic < 0.3);

        // Verify all 4 embedded PNGs exist and have valid PNG signatures.
        assert_eq!(res.embedded_textures.len(), 4);
        for suffix in ["albedo", "mr", "normal", "ao"] {
            let uri = format!("ranger_pbr_{suffix}.png");
            let bytes = res
                .embedded_textures
                .get(&uri)
                .unwrap_or_else(|| panic!("missing embedded texture {uri}"));
            assert!(bytes.starts_with(PNG_SIG), "invalid PNG header for {uri}");
        }

        // Verify distinct zone colors & PBR values directly in decoded pixels:
        // - warm skin pixels (high R > G > B)
        // - forest-olive cloth pixels (G > R and G > B)
        // - metallic brass belt buckle (MR B channel > 153 => metallic > 0.6)
        // - glossy eye cornea (MR G channel < 51 => roughness < 0.2)
        let albedo_px = decode_rgb_png(&res.embedded_textures["ranger_pbr_albedo.png"]);
        let mr_px = decode_rgb_png(&res.embedded_textures["ranger_pbr_mr.png"]);
        let normal_px = decode_rgb_png(&res.embedded_textures["ranger_pbr_normal.png"]);

        let mut warm_skin_pixels = 0usize;
        let mut olive_cloth_pixels = 0usize;
        let mut metallic_buckle_pixels = 0usize;
        let mut glossy_cornea_pixels = 0usize;
        let mut perturbed_normal_pixels = 0usize;

        for ((a, mr), n) in albedo_px
            .as_chunks::<3>()
            .0
            .iter()
            .zip(mr_px.as_chunks::<3>().0.iter())
            .zip(normal_px.as_chunks::<3>().0.iter())
        {
            if a[0] > 150 && a[0] > a[1] + 20 && a[1] > a[2] + 10 {
                warm_skin_pixels += 1;
            }
            if a[1] > 55 && a[1] > a[0] + 10 && a[1] > a[2] + 15 {
                olive_cloth_pixels += 1;
            }
            if mr[2] > 153 {
                metallic_buckle_pixels += 1;
            }
            if mr[1] < 51 && mr[2] < 25 {
                glossy_cornea_pixels += 1;
            }
            if n[0].abs_diff(128) >= 4 || n[1].abs_diff(128) >= 4 {
                perturbed_normal_pixels += 1;
            }
        }

        assert!(
            warm_skin_pixels > 200,
            "expected warm skin pixels on head/hands, got {warm_skin_pixels}"
        );
        assert!(
            olive_cloth_pixels > 500,
            "expected forest-olive tunic cloth pixels, got {olive_cloth_pixels}"
        );
        assert!(
            metallic_buckle_pixels > 10,
            "expected metallic brass buckle pixels (metallic > 0.6), got {metallic_buckle_pixels}"
        );
        assert!(
            glossy_cornea_pixels > 4,
            "expected glossy eye cornea pixels (roughness < 0.2), got {glossy_cornea_pixels}"
        );
        assert!(
            perturbed_normal_pixels > 1000,
            "expected crisp non-flat normal map relief, got {perturbed_normal_pixels}"
        );

        // Verify GLB export bundle validity with the single-draw-call Material + 4 PNGs.
        let mut export_options = Options::default();
        export_options.materials.insert(0, res.material.clone());
        validate_embedded_textures(&mesh, &export_options, &res.embedded_textures).unwrap();
        let bundle = AssetBundle {
            asset_name: "frontier_ranger",
            lod0: &mesh,
            lods: &[],
            colliders: &[],
        };
        let glb = glb_bundle(&bundle, &export_options, &res.embedded_textures).unwrap();
        let check = crate::export_checks::check_glb_bytes(&glb).unwrap();
        assert_eq!(check["ok"], json!(true), "{check}");

        eprintln!(
            "FrontierRanger 256x256: {elapsed_ms:.1} ms | coverage={:.2} | skin={warm_skin_pixels} olive={olive_cloth_pixels} buckle={metallic_buckle_pixels} eye={glossy_cornea_pixels}",
            res.coverage_ratio
        );
    }

    #[test]
    fn timber_wolf_paints_dorsal_ventral_fur_and_normal_relief() {
        let (mesh, role_faces) = unwrapped_character(CharacterArchetype::Quadruped);
        let spec = CharacterPaintSpec {
            preset: CharacterPaintPreset::TimberWolf,
            material_name: "wolf_pbr".into(),
            resolution: 128,
            seed: 7,
            role_faces,
            ..CharacterPaintSpec::default()
        };

        let res = synthesize_character_pbr(&mesh, &spec).unwrap();
        assert_eq!(res.embedded_textures.len(), 4);
        assert!(res.coverage_ratio > 0.25);
        assert!(
            res.facial_features_painted,
            "expected wolf snout/amber eyes to paint on Quadruped head"
        );

        let albedo_px = decode_rgb_png(&res.embedded_textures["wolf_pbr_albedo.png"]);
        let normal_px = decode_rgb_png(&res.embedded_textures["wolf_pbr_normal.png"]);

        let mut dark_dorsal_pixels = 0usize;
        let mut light_ventral_pixels = 0usize;
        let mut perturbed_normals = 0usize;

        for (a, n) in albedo_px
            .as_chunks::<3>()
            .0
            .iter()
            .zip(normal_px.as_chunks::<3>().0.iter())
        {
            let luma = (u16::from(a[0]) + u16::from(a[1]) + u16::from(a[2])) / 3;
            if luma < 72 {
                dark_dorsal_pixels += 1;
            } else if luma > 160 {
                light_ventral_pixels += 1;
            }
            if n[0].abs_diff(128) >= 4 || n[1].abs_diff(128) >= 4 {
                perturbed_normals += 1;
            }
        }

        assert!(
            dark_dorsal_pixels > 200,
            "expected dark charcoal dorsal saddle fur pixels, got {dark_dorsal_pixels}"
        );
        assert!(
            light_ventral_pixels > 200,
            "expected warm cream ventral belly/paw fur pixels, got {light_ventral_pixels}"
        );
        assert!(
            perturbed_normals > 500,
            "expected directional fur strand normal perturbation, got {perturbed_normals}"
        );
    }

    #[test]
    fn custom_preset_supports_explicit_faces_height_band_forged_metal_and_stitched_leather() {
        let (mesh, role_faces) = unwrapped_character(CharacterArchetype::Heroic);
        let chest_faces = role_faces.get("chest").cloned().unwrap_or_default();
        assert!(!chest_faces.is_empty());

        let spec = CharacterPaintSpec {
            preset: CharacterPaintPreset::Custom,
            material_name: "custom_char".into(),
            resolution: 128,
            seed: 99,
            bump_strength: 0.22,
            zones: vec![
                CharacterZoneRule {
                    name: "boots_leather".into(),
                    target: CharacterZoneTarget::HeightBand {
                        z_min_frac: 0.0,
                        z_max_frac: 0.25,
                        blend_width: 0.03,
                    },
                    material: CharacterZoneMaterial::StitchedLeather {
                        color: [0.32, 0.16, 0.08],
                        stitch_color: [0.75, 0.62, 0.35],
                        roughness: 0.58,
                    },
                },
                CharacterZoneRule {
                    name: "chest_plate".into(),
                    target: CharacterZoneTarget::Faces(chest_faces),
                    material: CharacterZoneMaterial::ForgedMetal {
                        color: [0.72, 0.74, 0.78],
                        metallic: 0.92,
                        roughness: 0.24,
                        wear: 0.50,
                    },
                },
            ],
            facial_paint: Some(FacialPaintSpec {
                enabled: true,
                war_paint_color: Some([0.75, 0.14, 0.12]),
                ..FacialPaintSpec::default()
            }),
            belt: Some(BeltPaintSpec::default()),
            role_faces,
        };

        let res = synthesize_character_pbr(&mesh, &spec).unwrap();
        assert_eq!(res.embedded_textures.len(), 4);
        assert!(res.zones_painted >= 3);
        assert!(res.facial_features_painted);
        assert!(
            res.mean_metallic > 0.05,
            "expected elevated metallic from ForgedMetal chest plate, got {}",
            res.mean_metallic
        );

        let mr_px = decode_rgb_png(&res.embedded_textures["custom_char_mr.png"]);
        let metal_px = mr_px
            .as_chunks::<3>()
            .0
            .iter()
            .filter(|mr| mr[2] > 180)
            .count();
        assert!(
            metal_px > 100,
            "expected ForgedMetal chest pixels with high metallic channel, got {metal_px}"
        );
    }

    #[test]
    fn rejects_mesh_missing_uvs_with_clear_hint() {
        let mut opts = CharacterBaseOptions::for_archetype(CharacterArchetype::Heroic);
        opts.resolution = 16;
        let mut base = build_character_base(&opts).unwrap();
        for face in base.mesh.faces.values_mut() {
            face.corner_uvs.fill([0.0, 0.0]);
        }
        let err = synthesize_character_pbr(&base.mesh, &CharacterPaintSpec::default())
            .expect_err("mesh with missing/degenerate UVs must be rejected");
        let msg = format!("{err:?}");
        assert!(
            msg.contains("run unwrap_and_pack_uvs first"),
            "expected UV hint in error message, got: {msg}"
        );
    }

    #[test]
    fn armored_knight_stylized_hero_and_height_band_fallback_all_succeed() {
        let (mesh, role_faces) = unwrapped_character(CharacterArchetype::Heroic);

        let knight = synthesize_character_pbr(
            &mesh,
            &CharacterPaintSpec {
                preset: CharacterPaintPreset::ArmoredKnight,
                material_name: "knight_pbr".into(),
                resolution: 128,
                role_faces: role_faces.clone(),
                ..CharacterPaintSpec::default()
            },
        )
        .unwrap();
        assert!(knight.coverage_ratio > 0.25);
        assert!(knight.facial_features_painted);
        assert!(
            knight.mean_metallic > 0.25,
            "ArmoredKnight must be substantially metallic, got {}",
            knight.mean_metallic
        );

        let hero = synthesize_character_pbr(
            &mesh,
            &CharacterPaintSpec {
                preset: CharacterPaintPreset::StylizedHero,
                material_name: "hero_pbr".into(),
                resolution: 128,
                role_faces,
                ..CharacterPaintSpec::default()
            },
        )
        .unwrap();
        assert!(hero.coverage_ratio > 0.25);
        assert!(hero.facial_features_painted);
        assert!(hero.zones_painted >= 4);

        // Height-band fallback with empty role_faces must also paint distinct zones & face cleanly.
        let fallback = synthesize_character_pbr(
            &mesh,
            &CharacterPaintSpec {
                preset: CharacterPaintPreset::FrontierRanger,
                material_name: "fallback_pbr".into(),
                resolution: 128,
                role_faces: BTreeMap::new(),
                ..CharacterPaintSpec::default()
            },
        )
        .unwrap();
        assert!(fallback.coverage_ratio > 0.25);
        assert!(fallback.facial_features_painted);
        assert!(fallback.zones_painted >= 4);
    }
}
