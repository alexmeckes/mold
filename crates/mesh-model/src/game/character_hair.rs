//! Procedural character hair, beard, eyebrows, and fur generator (`AlphaCards` and
//! watertight `StylizedClumps`) plus symmetry mirror-weld modeling (`mirror_weld_mesh`).

use super::*;
use std::f64::consts::{PI, TAU};

// ============================================================================
// 1. Procedural Hair, Beard, Eyebrows & Fur Generator
// ============================================================================

/// Grooming / fur silhouette preset for [`build_character_hair`].
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum HairStyle {
    ShortCrop,
    SweptBack,
    Ponytail,
    Braid,
    Mohawk,
    Beard,
    Eyebrows,
    FurCollar,
    ShoulderPelt,
}

impl HairStyle {
    /// Canonical `snake_case` identifier for this hair/fur style.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::ShortCrop => "short_crop",
            Self::SweptBack => "swept_back",
            Self::Ponytail => "ponytail",
            Self::Braid => "braid",
            Self::Mohawk => "mohawk",
            Self::Beard => "beard",
            Self::Eyebrows => "eyebrows",
            Self::FurCollar => "fur_collar",
            Self::ShoulderPelt => "shoulder_pelt",
        }
    }
}

/// Geometry representation mode for [`build_character_hair`].
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum HairGeometryMode {
    /// Open double-sided arched ribbon cards with procedural RGBA alpha-cutout PNG.
    AlphaCards,
    /// Watertight 4-sided diamond/leaf-section solid hair locks with opaque shading.
    StylizedClumps,
}

/// Parameters controlling [`build_character_hair`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct HairOptions {
    pub style: HairStyle,
    pub geometry_mode: HairGeometryMode,
    pub head_center: [f32; 3],
    pub head_radius: f32,
    pub strand_count: u32,
    pub strand_length: f32,
    pub strand_width: f32,
    pub segments_per_strand: u32,
    pub curl: f32,
    pub gravity: f32,
    pub seed: u64,
    pub base_color: [f32; 3],
    pub tip_color: [f32; 3],
    pub texture_resolution: u32,
    pub snap_offset: f32,
    pub custom_guides: Vec<Vec<[f32; 3]>>,
}

impl Default for HairOptions {
    fn default() -> Self {
        Self {
            style: HairStyle::SweptBack,
            geometry_mode: HairGeometryMode::AlphaCards,
            head_center: [0.0, 0.0, 1.55],
            head_radius: 0.13,
            strand_count: 18,
            strand_length: 0.24,
            strand_width: 0.055,
            segments_per_strand: 6,
            curl: 0.25,
            gravity: 0.45,
            seed: 42,
            base_color: [0.16, 0.11, 0.08],
            tip_color: [0.34, 0.24, 0.16],
            texture_resolution: 128,
            snap_offset: 0.004,
            custom_guides: Vec::new(),
        }
    }
}

/// Generated procedural hair/fur asset containing geometry, PBR material, and optional RGBA texture.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct HairAsset {
    pub mesh: PolyMesh,
    pub material: export::Material,
    pub embedded_textures: export::EmbeddedTextures,
    pub style: HairStyle,
    pub geometry_mode: HairGeometryMode,
    pub strand_count: usize,
    pub triangle_count: usize,
    pub is_alpha_masked: bool,
    pub snapped_to_surface: bool,
}

// ============================================================================
// 2. Symmetry Mirror-Weld Modeling Types
// ============================================================================

/// Cardinal symmetry plane axis (`axis == 0.0`) for [`mirror_weld_mesh`].
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum MirrorAxis {
    X,
    Y,
    Z,
}

impl MirrorAxis {
    fn index(self) -> usize {
        match self {
            Self::X => 0,
            Self::Y => 1,
            Self::Z => 2,
        }
    }
}

/// Parameters controlling [`mirror_weld_mesh`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct MirrorWeldOptions {
    pub axis: MirrorAxis,
    pub keep_positive: bool,
    pub clip_center: bool,
    pub weld_tolerance: f32,
    pub offset_mirrored_uv: bool,
}

impl Default for MirrorWeldOptions {
    fn default() -> Self {
        Self {
            axis: MirrorAxis::X,
            keep_positive: true,
            clip_center: true,
            weld_tolerance: 1e-3,
            offset_mirrored_uv: false,
        }
    }
}

/// Result of [`mirror_weld_mesh`] including symmetry topology summary.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct MirrorWeldReport {
    pub mesh: PolyMesh,
    pub source_faces: usize,
    pub mirrored_faces: usize,
    pub welded_center_vertices: usize,
    pub closed_manifold: bool,
}

// ============================================================================
// Shared Math & Deterministic PRNG Helpers
// ============================================================================

#[inline]
fn add3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

#[inline]
fn sub3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

#[inline]
fn scale3(v: [f64; 3], s: f64) -> [f64; 3] {
    [v[0] * s, v[1] * s, v[2] * s]
}

#[inline]
fn norm3(v: [f64; 3]) -> f64 {
    (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt()
}

#[inline]
fn dist_sq3(a: [f64; 3], b: [f64; 3]) -> f64 {
    let d = sub3(a, b);
    dot(d, d)
}

fn normalize3_or(v: [f64; 3], fallback: [f64; 3]) -> [f64; 3] {
    let n = norm3(v);
    if n.is_finite() && n > 1e-12 {
        [v[0] / n, v[1] / n, v[2] / n]
    } else {
        fallback
    }
}

fn to_f32_point(p: [f64; 3]) -> Result<[f32; 3], ModelError> {
    let out = [p[0] as f32, p[1] as f32, p[2] as f32];
    if out.iter().any(|v| !v.is_finite()) {
        return Err(invalid("generated hair vertex exceeds finite f32 range"));
    }
    Ok(out)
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
fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

#[inline]
fn lerp_rgb(a: [f64; 3], b: [f64; 3], t: f64) -> [f64; 3] {
    [
        lerp(a[0], b[0], t),
        lerp(a[1], b[1], t),
        lerp(a[2], b[2], t),
    ]
}

#[derive(Clone, Copy)]
struct SplitMix64(u64);

impl SplitMix64 {
    fn new(seed: u64) -> Self {
        Self(seed ^ 0x9e37_79b9_7f4a_7c15)
    }

    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn next_f64(&mut self) -> f64 {
        ((self.next_u64() >> 11) as f64) * (1.0 / ((1u64 << 53) as f64))
    }

    fn range(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (hi - lo) * self.next_f64()
    }
}

fn hash2_u64(ix: i32, iy: i32, seed: u64) -> f64 {
    let mut x = (ix as i64 as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15)
        ^ (iy as i64 as u64).wrapping_mul(0xbf58_476d_1ce4_e5b9)
        ^ seed.wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^= x >> 30;
    x = x.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x ^= x >> 27;
    x = x.wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^= x >> 31;
    ((x >> 11) as f64) * (1.0 / ((1u64 << 53) as f64))
}

fn value_noise_2d(x: f64, y: f64, seed: u64) -> f64 {
    let ix = x.floor() as i32;
    let iy = y.floor() as i32;
    let fx = x - f64::from(ix);
    let fy = y - f64::from(iy);
    let ux = fx * fx * (3.0 - 2.0 * fx);
    let uy = fy * fy * (3.0 - 2.0 * fy);
    let n00 = hash2_u64(ix, iy, seed);
    let n10 = hash2_u64(ix + 1, iy, seed);
    let n01 = hash2_u64(ix, iy + 1, seed);
    let n11 = hash2_u64(ix + 1, iy + 1, seed);
    lerp(lerp(n00, n10, ux), lerp(n01, n11, ux), uy)
}

fn fbm_2d(x: f64, y: f64, seed: u64) -> f64 {
    0.65 * value_noise_2d(x, y, seed)
        + 0.35 * value_noise_2d(x * 2.17 + 5.3, y * 2.17 + 1.9, seed.wrapping_add(37))
}

// ============================================================================
// Target Surface Closest-Point Accelerator
// ============================================================================

struct SurfaceTri {
    a: [f64; 3],
    b: [f64; 3],
    c: [f64; 3],
    normal: [f64; 3],
    aabb_min: [f64; 3],
    aabb_max: [f64; 3],
}

struct TargetSurfaceIndex {
    tris: Vec<SurfaceTri>,
}

impl TargetSurfaceIndex {
    fn from_mesh(surface: &PolyMesh) -> Result<Self, ModelError> {
        let tri = triangulate(surface)?;
        if tri.mesh.triangles.is_empty() {
            return Err(invalid("target_surface must contain at least one triangle"));
        }
        let mut tris = Vec::with_capacity(tri.mesh.triangles.len());
        for t in &tri.mesh.triangles {
            let a = tri.mesh.positions[t[0] as usize].map(f64::from);
            let b = tri.mesh.positions[t[1] as usize].map(f64::from);
            let c = tri.mesh.positions[t[2] as usize].map(f64::from);
            let n_raw = cross(sub3(b, a), sub3(c, a));
            let n_len = norm3(n_raw);
            if !n_len.is_finite() || n_len <= 1e-14 {
                continue;
            }
            let normal = scale3(n_raw, 1.0 / n_len);
            let aabb_min = [
                a[0].min(b[0]).min(c[0]),
                a[1].min(b[1]).min(c[1]),
                a[2].min(b[2]).min(c[2]),
            ];
            let aabb_max = [
                a[0].max(b[0]).max(c[0]),
                a[1].max(b[1]).max(c[1]),
                a[2].max(b[2]).max(c[2]),
            ];
            tris.push(SurfaceTri {
                a,
                b,
                c,
                normal,
                aabb_min,
                aabb_max,
            });
        }
        if tris.is_empty() {
            return Err(invalid("target_surface contains only degenerate triangles"));
        }
        Ok(Self { tris })
    }

    fn closest_point(&self, p: [f64; 3]) -> ([f64; 3], [f64; 3], f64) {
        let mut best_d2 = f64::INFINITY;
        let mut best_q = self.tris[0].a;
        let mut best_n = self.tris[0].normal;
        for tri in &self.tris {
            let mut box_d2 = 0.0;
            for ((&lo, &hi), &coord) in tri.aabb_min.iter().zip(&tri.aabb_max).zip(&p) {
                let d = (lo - coord).max(0.0).max(coord - hi);
                box_d2 += d * d;
            }
            if box_d2 >= best_d2 {
                continue;
            }
            let q = closest_point_on_triangle(p, tri.a, tri.b, tri.c);
            let d2 = dist_sq3(p, q);
            if d2 < best_d2 {
                best_d2 = d2;
                best_q = q;
                best_n = tri.normal;
            }
        }
        (best_q, best_n, best_d2.sqrt())
    }
}

/// Exact closest point on triangle `(a, b, c)` to query point `p` (Ericson Voronoi regions).
fn closest_point_on_triangle(p: [f64; 3], a: [f64; 3], b: [f64; 3], c: [f64; 3]) -> [f64; 3] {
    let ab = sub3(b, a);
    let ac = sub3(c, a);
    let ap = sub3(p, a);
    let d1 = dot(ab, ap);
    let d2 = dot(ac, ap);
    if d1 <= 0.0 && d2 <= 0.0 {
        return a;
    }

    let bp = sub3(p, b);
    let d3 = dot(ab, bp);
    let d4 = dot(ac, bp);
    if d3 >= 0.0 && d4 <= d3 {
        return b;
    }

    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let v = d1 / (d1 - d3);
        return add3(a, scale3(ab, v));
    }

    let cp = sub3(p, c);
    let d5 = dot(ab, cp);
    let d6 = dot(ac, cp);
    if d6 >= 0.0 && d5 <= d6 {
        return c;
    }

    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let w = d2 / (d2 - d6);
        return add3(a, scale3(ac, w));
    }

    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        return add3(b, scale3(sub3(c, b), w));
    }

    let denom = 1.0 / (va + vb + vc);
    let v = vb * denom;
    let w = vc * denom;
    add3(a, add3(scale3(ab, v), scale3(ac, w)))
}

/// Exact squared distance between 3D line segments `p1..q1` and `p2..q2`.
fn segment_distance_sq(p1: [f64; 3], q1: [f64; 3], p2: [f64; 3], q2: [f64; 3]) -> f64 {
    let d1 = sub3(q1, p1);
    let d2 = sub3(q2, p2);
    let r = sub3(p1, p2);
    let a = dot(d1, d1);
    let e = dot(d2, d2);
    let f = dot(d2, r);

    let (s, t) = if a <= 1e-18 && e <= 1e-18 {
        (0.0, 0.0)
    } else if a <= 1e-18 {
        (0.0, (f / e).clamp(0.0, 1.0))
    } else {
        let c = dot(d1, r);
        if e <= 1e-18 {
            ((-c / a).clamp(0.0, 1.0), 0.0)
        } else {
            let b = dot(d1, d2);
            let denom = a * e - b * b;
            let mut s = if denom > 1e-18 {
                ((b * f - c * e) / denom).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let mut t = (b * s + f) / e;
            if t < 0.0 {
                t = 0.0;
                s = (-c / a).clamp(0.0, 1.0);
            } else if t > 1.0 {
                t = 1.0;
                s = ((b - c) / a).clamp(0.0, 1.0);
            }
            (s, t)
        }
    };

    let c1 = add3(p1, scale3(d1, s));
    let c2 = add3(p2, scale3(d2, t));
    dist_sq3(c1, c2)
}

fn closest_point_on_segment(p: [f64; 3], a: [f64; 3], b: [f64; 3]) -> ([f64; 3], f64) {
    let ab = sub3(b, a);
    let len2 = dot(ab, ab);
    if len2 <= 1e-18 {
        return (a, 0.0);
    }
    let t = (dot(sub3(p, a), ab) / len2).clamp(0.0, 1.0);
    (add3(a, scale3(ab, t)), t)
}

// ============================================================================
// Procedural Hair Guide Generation
// ============================================================================

struct StrandGuide {
    points: Vec<[f64; 3]>,
    outward_hint: [f64; 3],
    width_scale: f64,
    layer_offset: f64,
}

struct StyleGuideCtx {
    idx: usize,
    count: usize,
    u: f64,
    segs: usize,
    center: [f64; 3],
    radius: f64,
    base_len: f64,
    curl: f64,
    gravity: f64,
    layer_offset: f64,
}

fn spherical_dir(azimuth: f64, elevation: f64) -> [f64; 3] {
    // azimuth = 0 -> +Y (front face), +PI/2 -> +X (right), PI -> -Y (back), -PI/2 -> -X (left)
    let cos_el = elevation.cos();
    [
        azimuth.sin() * cos_el,
        azimuth.cos() * cos_el,
        elevation.sin(),
    ]
}

fn sanitize_guide_points(guide: &mut StrandGuide) {
    let fallback_dir = normalize3_or(guide.outward_hint, [0.0, 0.0, -1.0]);
    for k in 1..guide.points.len() {
        let prev = guide.points[k - 1];
        let diff = sub3(guide.points[k], prev);
        let len = norm3(diff);
        if len < 1.5e-3 {
            let dir = if len > 1e-8 {
                scale3(diff, 1.0 / len)
            } else if k >= 2 {
                normalize3_or(sub3(prev, guide.points[k - 2]), fallback_dir)
            } else {
                fallback_dir
            };
            guide.points[k] = add3(prev, scale3(dir, 2.5e-3));
        }
    }
}

fn build_procedural_guides(
    options: &HairOptions,
    surface: Option<&TargetSurfaceIndex>,
) -> Result<Vec<StrandGuide>, ModelError> {
    if !options.custom_guides.is_empty() {
        return build_custom_guides(options, surface);
    }

    let count = options.strand_count as usize;
    let segs = options.segments_per_strand as usize;
    let center = options.head_center.map(f64::from);
    let radius = f64::from(options.head_radius);
    let base_len = f64::from(options.strand_length);
    let curl = f64::from(options.curl);
    let gravity = f64::from(options.gravity);
    let snap_offset = f64::from(options.snap_offset);
    let mut rng = SplitMix64::new(
        options.seed ^ (options.style as u64 + 1).wrapping_mul(0x517c_c1b7_2722_0a95),
    );

    let mut guides = Vec::with_capacity(count);
    for idx in 0..count {
        let u = if count > 1 {
            idx as f64 / (count - 1) as f64
        } else {
            0.5
        };
        let layer_offset = 0.002 + (idx % 4) as f64 * 0.0035;
        let ctx = StyleGuideCtx {
            idx,
            count,
            u,
            segs,
            center,
            radius,
            base_len,
            curl,
            gravity,
            layer_offset,
        };

        let guide = match options.style {
            HairStyle::ShortCrop => build_short_crop_guide(&ctx, &mut rng),
            HairStyle::SweptBack => build_swept_back_guide(&ctx, &mut rng),
            HairStyle::Ponytail => build_ponytail_guide(&ctx, &mut rng),
            HairStyle::Braid => build_braid_guide(&ctx),
            HairStyle::Mohawk => build_mohawk_guide(&ctx, &mut rng),
            HairStyle::Beard => build_beard_guide(&ctx, &mut rng),
            HairStyle::Eyebrows => build_eyebrows_guide(&ctx),
            HairStyle::FurCollar => build_fur_collar_guide(&ctx, &mut rng),
            HairStyle::ShoulderPelt => build_shoulder_pelt_guide(&ctx, &mut rng),
        };
        guides.push(guide);
    }

    if let Some(surf) = surface {
        let extra_clear = match options.geometry_mode {
            HairGeometryMode::AlphaCards => 0.002,
            HairGeometryMode::StylizedClumps => 0.004,
        };
        for guide in &mut guides {
            snap_guide_to_surface(guide, surf, snap_offset, extra_clear);
            sanitize_guide_points(guide);
        }
    } else {
        for guide in &mut guides {
            sanitize_guide_points(guide);
        }
    }

    Ok(guides)
}

fn build_custom_guides(
    options: &HairOptions,
    surface: Option<&TargetSurfaceIndex>,
) -> Result<Vec<StrandGuide>, ModelError> {
    let center = options.head_center.map(f64::from);
    let snap_offset = f64::from(options.snap_offset);
    let mut guides = Vec::with_capacity(options.custom_guides.len());

    for (idx, raw) in options.custom_guides.iter().enumerate() {
        if raw.len() < 2 {
            return Err(invalid(format!(
                "custom_guides[{idx}] requires at least 2 points"
            )));
        }
        if raw.iter().flatten().any(|v| !v.is_finite()) {
            return Err(invalid(format!(
                "custom_guides[{idx}] contains nonfinite coordinates"
            )));
        }
        let mut pts: Vec<[f64; 3]> = Vec::with_capacity(raw.len());
        for p in raw {
            let p64 = p.map(f64::from);
            if pts.last().is_none_or(|&prev| dist_sq3(prev, p64) > 1e-10) {
                pts.push(p64);
            }
        }
        if pts.len() < 2 {
            return Err(invalid(format!(
                "custom_guides[{idx}] has degenerate zero-length polyline"
            )));
        }
        let outward_hint = normalize3_or(sub3(pts[0], center), [0.0, 0.0, 1.0]);
        let mut guide = StrandGuide {
            points: pts,
            outward_hint,
            width_scale: 1.0,
            layer_offset: (idx % 4) as f64 * 0.003,
        };
        if let Some(surf) = surface {
            snap_guide_to_surface(&mut guide, surf, snap_offset, 0.002);
        }
        sanitize_guide_points(&mut guide);
        guides.push(guide);
    }

    Ok(guides)
}

fn snap_guide_to_surface(
    guide: &mut StrandGuide,
    surface: &TargetSurfaceIndex,
    snap_offset: f64,
    extra_clear: f64,
) {
    if guide.points.is_empty() {
        return;
    }
    let old_root = guide.points[0];
    let (q0, n0, _) = surface.closest_point(old_root);
    let new_root = add3(q0, scale3(n0, snap_offset));
    let root_delta = sub3(new_root, old_root);
    guide.points[0] = new_root;
    guide.outward_hint = n0;

    let body_clearance = snap_offset + extra_clear;
    for k in 1..guide.points.len() {
        let mut p = add3(guide.points[k], root_delta);
        let (q, n, _) = surface.closest_point(p);
        let signed = dot(sub3(p, q), n);
        if signed < body_clearance {
            p = add3(q, scale3(n, body_clearance));
        }
        guide.points[k] = p;
    }
}

struct GuideIntegrateParams {
    root: [f64; 3],
    initial_dir: [f64; 3],
    outward: [f64; 3],
    length: f64,
    segs: usize,
    curl: f64,
    gravity: f64,
    phase: f64,
    keep_outside_head: Option<([f64; 3], f64)>,
}

fn integrate_guide_curve(params: &GuideIntegrateParams) -> Vec<[f64; 3]> {
    let mut pts = Vec::with_capacity(params.segs + 1);
    pts.push(params.root);

    let mut dir = normalize3_or(params.initial_dir, [0.0, -1.0, 0.0]);
    let ds = params.length / params.segs as f64;
    let grav_vec = [0.0, 0.0, -params.gravity];

    let mut lateral = cross(params.outward, dir);
    if norm3(lateral) < 1e-6 {
        lateral = cross([0.0, 0.0, 1.0], dir);
    }
    lateral = normalize3_or(lateral, [1.0, 0.0, 0.0]);
    let lift = normalize3_or(cross(dir, lateral), params.outward);

    for s in 1..=params.segs {
        let t = s as f64 / params.segs as f64;
        let grav_step = scale3(
            grav_vec,
            0.42 * (0.35 + 0.65 * t) / params.segs as f64 * 4.0,
        );
        let wave_angle = t * TAU * (1.2 + 0.6 * params.curl) + params.phase;
        let curl_amp = 0.22 * params.curl * t;
        let curl_step = add3(
            scale3(lateral, curl_amp * wave_angle.sin()),
            scale3(lift, 0.55 * curl_amp * wave_angle.cos()),
        );
        dir = normalize3_or(add3(dir, add3(grav_step, curl_step)), [0.0, 0.0, -1.0]);
        let prev = pts[s - 1];
        let mut next = add3(prev, scale3(dir, ds));

        if let Some((head_center, min_r)) = params.keep_outside_head {
            let rel = sub3(next, head_center);
            let dist = norm3(rel);
            if dist < min_r {
                let radial = normalize3_or(rel, params.outward);
                next = add3(head_center, scale3(radial, min_r));
                let corrected = sub3(next, prev);
                if norm3(corrected) > 1e-6 {
                    dir = normalize3_or(corrected, dir);
                }
            }
        }
        pts.push(next);
    }
    pts
}

fn build_short_crop_guide(ctx: &StyleGuideCtx, rng: &mut SplitMix64) -> StrandGuide {
    let tiers = (ctx.count as f64).sqrt().round().clamp(2.0, 5.0) as usize;
    let tier = ctx.idx % tiers;
    let slot = ctx.idx / tiers;
    let per_tier = ctx.count.div_ceil(tiers).max(1);
    let tier_frac = tier as f64 / (tiers - 1).max(1) as f64;
    let el = lerp(0.12 * PI, 0.44 * PI, tier_frac) + rng.range(-0.025, 0.025);

    let az_span = if tier_frac > 0.55 { TAU } else { 1.48 * PI };
    let az_start = if tier_frac > 0.55 { 0.0 } else { 0.26 * PI };
    let slot_frac = (slot as f64 + 0.5) / per_tier as f64;
    let az = az_start + slot_frac * az_span + (tier as f64 * 0.37) + rng.range(-0.04, 0.04);

    let outward = spherical_dir(az, el);
    let root_r = ctx.radius + 0.003 + tier_frac * 0.012 + ctx.layer_offset;
    let root = add3(ctx.center, scale3(outward, root_r));

    let flow = if outward[2] > 0.72 {
        [outward[0] * 0.35, 0.72, -0.35]
    } else {
        [outward[0] * 0.30, outward[1] * 0.30 - 0.35, -0.82]
    };
    let initial_dir = normalize3_or(add3(flow, scale3(outward, 0.18)), [0.0, -0.5, -0.86]);
    let eff_len = (ctx.base_len * 0.52 * rng.range(0.86, 1.14)).max(0.03);
    let pts = integrate_guide_curve(&GuideIntegrateParams {
        root,
        initial_dir,
        outward,
        length: eff_len,
        segs: ctx.segs,
        curl: ctx.curl * 0.65,
        gravity: ctx.gravity * 0.85,
        phase: rng.range(0.0, TAU),
        keep_outside_head: Some((ctx.center, ctx.radius + 0.002 + tier_frac * 0.008)),
    });
    StrandGuide {
        points: pts,
        outward_hint: outward,
        width_scale: 0.85,
        layer_offset: ctx.layer_offset,
    }
}

fn build_swept_back_guide(ctx: &StyleGuideCtx, rng: &mut SplitMix64) -> StrandGuide {
    let rows = 3usize.min(ctx.count.max(1));
    let row = ctx.idx % rows;
    let col = ctx.idx / rows;
    let per_row = ctx.count.div_ceil(rows).max(1);
    let row_frac = if rows > 1 {
        row as f64 / (rows - 1) as f64
    } else {
        0.5
    };
    let col_frac = if per_row > 1 {
        col as f64 / (per_row - 1) as f64
    } else {
        0.5
    };

    let side_angle = lerp(-0.62 * PI, 0.62 * PI, col_frac) + rng.range(-0.03, 0.03);
    let el = lerp(0.24 * PI, 0.45 * PI, 1.0 - (col_frac - 0.5).abs() * 1.15) - row_frac * 0.14 * PI;
    let az = if row == 0 {
        side_angle * 0.72
    } else if row == 1 {
        side_angle * 0.92
    } else {
        PI + lerp(-0.55 * PI, 0.55 * PI, col_frac)
    };
    let outward = spherical_dir(az, el.clamp(0.06 * PI, 0.48 * PI));
    let shell_r = ctx.radius + 0.004 + (1.0 - row_frac) * 0.014 + ctx.layer_offset;
    let root = add3(ctx.center, scale3(outward, shell_r));

    let initial_dir = normalize3_or(
        [
            outward[0] * 0.35,
            -0.88 - 0.15 * row_frac,
            0.34 * (1.0 - row_frac) - 0.25 * row_frac,
        ],
        [0.0, -0.95, -0.31],
    );
    let eff_len = (ctx.base_len * lerp(1.08, 0.84, row_frac) * rng.range(0.92, 1.08)).max(0.04);
    let pts = integrate_guide_curve(&GuideIntegrateParams {
        root,
        initial_dir,
        outward,
        length: eff_len,
        segs: ctx.segs,
        curl: ctx.curl,
        gravity: ctx.gravity,
        phase: rng.range(0.0, TAU),
        keep_outside_head: Some((ctx.center, ctx.radius + 0.004 + (1.0 - row_frac) * 0.010)),
    });
    StrandGuide {
        points: pts,
        outward_hint: outward,
        width_scale: 1.0,
        layer_offset: ctx.layer_offset,
    }
}

fn build_ponytail_guide(ctx: &StyleGuideCtx, rng: &mut SplitMix64) -> StrandGuide {
    let golden = 2.399_963_229_728_653;
    let t = (ctx.idx as f64 + 0.5) / ctx.count as f64;
    let ring_r = ctx.radius * (0.12 + 0.24 * t.sqrt());
    let ang = ctx.idx as f64 * golden;

    let tie_center = add3(ctx.center, [0.0, -ctx.radius * 1.02, ctx.radius * 0.30]);
    let radial_x = ang.cos();
    let radial_z = ang.sin();
    let root = add3(
        tie_center,
        [
            ring_r * radial_x,
            -0.004 - 0.010 * t,
            ring_r * radial_z * 0.85,
        ],
    );
    let outward = normalize3_or(
        [radial_x * 0.65, -0.75, radial_z * 0.45 + 0.15],
        [0.0, -1.0, 0.0],
    );

    let splay = 0.28 + 0.25 * t.sqrt();
    let initial_dir = normalize3_or(
        [radial_x * splay, -0.82 - 0.12 * t, 0.38 + radial_z * 0.22],
        [0.0, -0.9, 0.3],
    );
    let eff_len = (ctx.base_len * 1.32 * rng.range(0.90, 1.12)).max(0.05);
    let pts = integrate_guide_curve(&GuideIntegrateParams {
        root,
        initial_dir,
        outward,
        length: eff_len,
        segs: ctx.segs,
        curl: ctx.curl * 0.85,
        gravity: (ctx.gravity * 1.35).max(0.55),
        phase: ang,
        keep_outside_head: Some((ctx.center, ctx.radius + 0.004)),
    });
    StrandGuide {
        points: pts,
        outward_hint: outward,
        width_scale: 0.90,
        layer_offset: ctx.layer_offset,
    }
}

fn build_braid_guide(ctx: &StyleGuideCtx) -> StrandGuide {
    // True 3-strand Lissajous figure-8 plait (sin(u), sin(2u)) guaranteeing non-crossing lanes,
    // with staggered root ring offsets so multi-layer braids stay cleanly separated when snapped.
    let lane = ctx.idx % 3;
    let layer = ctx.idx / 3;
    let layers_total = ctx.count.div_ceil(3).max(1);
    let phase = lane as f64 * (TAU / 3.0);

    let anchor = add3(ctx.center, [0.0, -ctx.radius * 1.08, ctx.radius * 0.22]);
    let braid_len = (ctx.base_len * 1.35).max(0.08);
    let amp_x = (ctx.radius * 0.22).max(0.020);
    let amp_y = (ctx.radius * 0.12).max(0.012);
    let turns = 1.0 + 0.35 * ctx.curl.min(1.0);
    let layer_centered = layer as f64 - 0.5 * (layers_total - 1) as f64;
    // Separate multi-layer braids cleanly in X (twin/multi-braids across the back of the head)
    // so snapping onto a convex head surface never collapses layers onto the same point.
    let layer_x_off = layer_centered * (2.6 * amp_x + 0.016);
    let layer_y_off = -(layer_centered.abs()) * 0.008;
    let layer_z_off = -(layer_centered.abs()) * 0.008;

    let mut pts = Vec::with_capacity(ctx.segs + 1);
    for s in 0..=ctx.segs {
        let t = s as f64 / ctx.segs as f64;
        let taper = 1.0 - 0.42 * t;
        let u = t * turns * TAU + phase;
        let px = anchor[0] + layer_x_off + amp_x * taper * u.sin();
        let py = anchor[1] + layer_y_off - 0.14 * braid_len * t + amp_y * taper * (2.0 * u).sin();
        let pz = anchor[2] + layer_z_off - braid_len * t;
        pts.push([px, py, pz]);
    }
    let outward = normalize3_or([phase.sin() * 0.4, -0.9, 0.15], [0.0, -1.0, 0.0]);
    StrandGuide {
        points: pts,
        outward_hint: outward,
        width_scale: 0.72,
        layer_offset: ctx.layer_offset,
    }
}

fn build_mohawk_guide(ctx: &StyleGuideCtx, rng: &mut SplitMix64) -> StrandGuide {
    let arc_angle = lerp(0.18 * PI, 0.88 * PI, ctx.u);
    let y_dir = arc_angle.cos();
    let z_dir = arc_angle.sin();
    let side_stagger = if ctx.count > 10 {
        let lane = (ctx.idx % 3) as f64 - 1.0;
        lane * 0.095 * ctx.radius
    } else {
        0.0
    };
    let outward = normalize3_or(
        [side_stagger / ctx.radius.max(1e-4) * 0.35, y_dir, z_dir],
        [0.0, 0.0, 1.0],
    );
    let root = add3(
        ctx.center,
        [
            side_stagger,
            y_dir * (ctx.radius + 0.004),
            z_dir * (ctx.radius + 0.004),
        ],
    );
    let initial_dir = normalize3_or(
        [side_stagger * 0.6, outward[1] - 0.24, outward[2] + 0.18],
        outward,
    );
    let crest_profile = 0.72 + 0.42 * (PI * ctx.u).sin();
    let eff_len = (ctx.base_len * 0.78 * crest_profile * rng.range(0.92, 1.08)).max(0.035);
    let pts = integrate_guide_curve(&GuideIntegrateParams {
        root,
        initial_dir,
        outward,
        length: eff_len,
        segs: ctx.segs,
        curl: ctx.curl * 0.35,
        gravity: ctx.gravity * 0.16,
        phase: rng.range(0.0, TAU),
        keep_outside_head: Some((ctx.center, ctx.radius + 0.003)),
    });
    StrandGuide {
        points: pts,
        outward_hint: [1.0, 0.0, 0.0],
        width_scale: 0.90,
        layer_offset: ctx.layer_offset,
    }
}

fn build_beard_guide(ctx: &StyleGuideCtx, rng: &mut SplitMix64) -> StrandGuide {
    let rows = 3usize.min(ctx.count.max(1));
    let row = ctx.idx % rows;
    let col = ctx.idx / rows;
    let per_row = ctx.count.div_ceil(rows).max(1);
    let row_frac = if rows > 1 {
        row as f64 / (rows - 1) as f64
    } else {
        0.5
    };
    let col_frac = if per_row > 1 {
        col as f64 / (per_row - 1) as f64
    } else {
        0.5
    };

    let az = lerp(-0.36 * PI, 0.36 * PI, col_frac) + rng.range(-0.025, 0.025);
    let el = lerp(-0.40 * PI, -0.14 * PI, row_frac) + (col_frac - 0.5).abs() * 0.10 * PI;
    let outward = spherical_dir(az, el);
    let shell_r = ctx.radius + 0.004 + row_frac * 0.010 + ctx.layer_offset;
    let root = add3(ctx.center, scale3(outward, shell_r));

    let chin_weight = 1.0 - 0.45 * (2.0 * (col_frac - 0.5)).abs();
    let initial_dir = normalize3_or(
        [outward[0] * 0.26, outward[1] * 0.34 + 0.16, -0.90],
        [0.0, 0.25, -0.96],
    );
    let eff_len = (ctx.base_len * 0.72 * chin_weight * rng.range(0.90, 1.10)).max(0.03);
    let pts = integrate_guide_curve(&GuideIntegrateParams {
        root,
        initial_dir,
        outward,
        length: eff_len,
        segs: ctx.segs,
        curl: ctx.curl * 0.75,
        gravity: (ctx.gravity * 1.15).max(0.40),
        phase: rng.range(0.0, TAU),
        keep_outside_head: Some((ctx.center, ctx.radius + 0.003)),
    });
    StrandGuide {
        points: pts,
        outward_hint: outward,
        width_scale: 0.78,
        layer_offset: ctx.layer_offset,
    }
}

fn build_eyebrows_guide(ctx: &StyleGuideCtx) -> StrandGuide {
    let is_right = ctx.idx.is_multiple_of(2);
    let side = if is_right { 1.0_f64 } else { -1.0_f64 };
    let pair_idx = ctx.idx / 2;
    let pairs = ctx.count.div_ceil(2).max(1);
    let frac = if pairs > 1 {
        pair_idx as f64 / (pairs - 1) as f64
    } else {
        0.5
    };

    let brow_x = side * ctx.radius * lerp(0.14, 0.48, frac);
    let lane = (pair_idx % 3) as f64 - 1.0;
    let brow_arch_z = ctx.radius * (0.24 + 0.09 * (PI * frac).sin() - 0.03 * frac) + lane * 0.008;
    let y_sq = (ctx.radius * ctx.radius - brow_x * brow_x - brow_arch_z * brow_arch_z)
        .max(0.04 * ctx.radius * ctx.radius);
    let brow_y = y_sq.sqrt() + 0.006 + (pair_idx as f64) * 0.004;

    let root = add3(ctx.center, [brow_x, brow_y, brow_arch_z]);
    let outward = normalize3_or([brow_x, brow_y, brow_arch_z], [0.0, 1.0, 0.2]);

    let arch_slope_z = 0.25 * (PI * frac).cos() + 0.12 * lane;
    let initial_dir = normalize3_or(
        [side * 0.88, -0.22 * (0.3 + frac), arch_slope_z],
        [side, -0.2, 0.0],
    );
    let eff_len = (ctx.base_len * 0.14).clamp(0.10 * ctx.radius, 0.22 * ctx.radius);
    let pts = integrate_guide_curve(&GuideIntegrateParams {
        root,
        initial_dir,
        outward,
        length: eff_len,
        segs: ctx.segs,
        curl: ctx.curl * 0.15,
        gravity: ctx.gravity * 0.08,
        phase: frac * PI,
        keep_outside_head: Some((ctx.center, ctx.radius + 0.003)),
    });
    StrandGuide {
        points: pts,
        outward_hint: outward,
        width_scale: 0.36,
        layer_offset: ctx.layer_offset * 0.4,
    }
}

fn build_fur_collar_guide(ctx: &StyleGuideCtx, rng: &mut SplitMix64) -> StrandGuide {
    let rings = 2usize.min(ctx.count.max(1));
    let ring = ctx.idx % rings;
    let slot = ctx.idx / rings;
    let per_ring = ctx.count.div_ceil(rings).max(1);
    let ring_frac = if rings > 1 {
        ring as f64 / (rings - 1) as f64
    } else {
        0.0
    };
    let az = (slot as f64 + 0.5 * ring_frac) * TAU / per_ring as f64 + rng.range(-0.04, 0.04);

    let collar_r = ctx.radius * lerp(1.08, 1.38, ring_frac);
    let collar_z = ctx.center[2] - ctx.radius * lerp(1.18, 1.48, ring_frac);
    let rx = az.sin();
    let ry = az.cos();
    let root = [
        ctx.center[0] + rx * collar_r,
        ctx.center[1] + ry * collar_r,
        collar_z,
    ];
    let outward = normalize3_or([rx, ry, 0.45], [0.0, 0.0, 1.0]);
    let initial_dir = normalize3_or([rx * 0.72, ry * 0.72, -0.68], [0.0, 0.0, -1.0]);
    let eff_len = (ctx.base_len * lerp(0.68, 0.84, ring_frac) * rng.range(0.88, 1.12)).max(0.04);
    let pts = integrate_guide_curve(&GuideIntegrateParams {
        root,
        initial_dir,
        outward,
        length: eff_len,
        segs: ctx.segs,
        curl: ctx.curl * 0.85,
        gravity: ctx.gravity * 0.95,
        phase: rng.range(0.0, TAU),
        keep_outside_head: Some((ctx.center, ctx.radius + 0.004)),
    });
    StrandGuide {
        points: pts,
        outward_hint: outward,
        width_scale: 1.05,
        layer_offset: ctx.layer_offset,
    }
}

fn build_shoulder_pelt_guide(ctx: &StyleGuideCtx, rng: &mut SplitMix64) -> StrandGuide {
    let tiers = 3usize.min(ctx.count.max(1));
    let tier = ctx.idx % tiers;
    let slot = ctx.idx / tiers;
    let per_tier = ctx.count.div_ceil(tiers).max(1);
    let tier_frac = if tiers > 1 {
        tier as f64 / (tiers - 1) as f64
    } else {
        0.5
    };
    let slot_frac = if per_tier > 1 {
        slot as f64 / (per_tier - 1) as f64
    } else {
        0.5
    };

    // Stagger azimuth across tiers so pelt locks shingle cleanly and stay separated if snapped.
    let az =
        lerp(-0.26 * PI, -1.26 * PI, slot_frac) + (tier_frac - 0.5) * 0.14 + rng.range(-0.03, 0.03);
    let rx = az.sin();
    let ry = az.cos();
    let shoulder_r = ctx.radius * lerp(1.15, 1.95, tier_frac);
    let shoulder_z = ctx.center[2]
        - ctx.radius * lerp(1.12, 1.72, tier_frac)
        - 0.18 * ctx.radius * (slot_frac - 0.35).abs();
    let root = [
        ctx.center[0] + rx * shoulder_r - 0.16 * ctx.radius,
        ctx.center[1] + ry * shoulder_r,
        shoulder_z,
    ];
    let outward = normalize3_or([rx * 0.78, ry * 0.78, 0.58], [0.0, -0.7, 0.7]);
    let initial_dir = normalize3_or([rx * 0.58, ry * 0.58 - 0.25, -0.76], [0.0, -0.4, -0.9]);
    let eff_len = (ctx.base_len * lerp(0.95, 1.25, tier_frac) * rng.range(0.88, 1.14)).max(0.05);
    let pts = integrate_guide_curve(&GuideIntegrateParams {
        root,
        initial_dir,
        outward,
        length: eff_len,
        segs: ctx.segs,
        curl: ctx.curl * 0.90,
        gravity: (ctx.gravity * 1.10).max(0.40),
        phase: rng.range(0.0, TAU),
        keep_outside_head: Some((ctx.center, ctx.radius + 0.005)),
    });
    StrandGuide {
        points: pts,
        outward_hint: outward,
        width_scale: 1.15,
        layer_offset: ctx.layer_offset,
    }
}

// ============================================================================
// Smooth Parallel-Transport (Bishop) Frame Along Hair Guide
// ============================================================================

struct GuideFrame {
    tangent: [f64; 3],
    normal: [f64; 3],
    binormal: [f64; 3],
}

fn compute_guide_frames(
    pts: &[[f64; 3]],
    outward_hint: [f64; 3],
) -> Result<Vec<GuideFrame>, ModelError> {
    let n = pts.len();
    if n < 2 {
        return Err(invalid("hair guide requires at least 2 points"));
    }
    let mut tangents = Vec::with_capacity(n);
    for i in 0..n {
        let t = if i == 0 {
            normalize3_or(sub3(pts[1], pts[0]), [0.0, 0.0, -1.0])
        } else if i + 1 == n {
            normalize3_or(sub3(pts[n - 1], pts[n - 2]), [0.0, 0.0, -1.0])
        } else {
            let a = normalize3_or(sub3(pts[i], pts[i - 1]), [0.0, 0.0, -1.0]);
            let b = normalize3_or(sub3(pts[i + 1], pts[i]), a);
            normalize3_or(add3(a, b), a)
        };
        tangents.push(t);
    }

    let t0 = tangents[0];
    let proj_hint = sub3(outward_hint, scale3(t0, dot(outward_hint, t0)));
    let mut normal = if norm3(proj_hint) > 1e-5 {
        normalize3_or(proj_hint, [0.0, 0.0, 1.0])
    } else {
        let ref_v = if t0[2].abs() < 0.9 {
            [0.0, 0.0, 1.0]
        } else {
            [1.0, 0.0, 0.0]
        };
        normalize3_or(sub3(ref_v, scale3(t0, dot(ref_v, t0))), [1.0, 0.0, 0.0])
    };
    let binormal0 = normalize3_or(cross(t0, normal), [1.0, 0.0, 0.0]);
    normal = normalize3_or(cross(binormal0, t0), normal);

    let mut frames = Vec::with_capacity(n);
    frames.push(GuideFrame {
        tangent: t0,
        normal,
        binormal: binormal0,
    });

    for i in 1..n {
        let prev_t = tangents[i - 1];
        let t = tangents[i];
        let c = dot(prev_t, t).clamp(-1.0, 1.0);
        if c > -0.99999 {
            let axis = cross(prev_t, t);
            let axn = cross(axis, normal);
            let axaxn = cross(axis, axn);
            let inv = 1.0 / (1.0 + c);
            normal = [
                normal[0] + axn[0] + axaxn[0] * inv,
                normal[1] + axn[1] + axaxn[1] * inv,
                normal[2] + axn[2] + axaxn[2] * inv,
            ];
        }
        let proj = sub3(normal, scale3(t, dot(normal, t)));
        if norm3(proj) > 1e-6 {
            normal = normalize3_or(proj, normal);
        } else {
            let ref_v = if t[2].abs() < 0.9 {
                [0.0, 0.0, 1.0]
            } else {
                [1.0, 0.0, 0.0]
            };
            normal = normalize3_or(sub3(ref_v, scale3(t, dot(ref_v, t))), [1.0, 0.0, 0.0]);
        }
        let binormal = normalize3_or(cross(t, normal), [1.0, 0.0, 0.0]);
        normal = normalize3_or(cross(binormal, t), normal);
        frames.push(GuideFrame {
            tangent: t,
            normal,
            binormal,
        });
    }
    Ok(frames)
}

// ============================================================================
// AlphaCards Mesh & Parallel Anisotropic RGBA Strand Texture Synthesis
// ============================================================================

fn card_vertex_color(v: f32) -> [f32; 4] {
    let t = v.clamp(0.0, 1.0);
    let r = 0.42 + 0.58 * t;
    let g = 0.40 + 0.60 * t;
    let b = 0.38 + 0.62 * t;
    [r, g, b, 1.0]
}

fn clump_vertex_color(base_color: [f32; 3], tip_color: [f32; 3], v: f32) -> [f32; 4] {
    let t = v.clamp(0.0, 1.0);
    let ao = 0.55 + 0.45 * t;
    let r = ((base_color[0] + (tip_color[0] - base_color[0]) * t) * ao).clamp(0.0, 1.0);
    let g = ((base_color[1] + (tip_color[1] - base_color[1]) * t) * ao).clamp(0.0, 1.0);
    let b = ((base_color[2] + (tip_color[2] - base_color[2]) * t) * ao).clamp(0.0, 1.0);
    [r, g, b, 1.0]
}

fn build_alpha_cards_mesh(
    guides: &[StrandGuide],
    options: &HairOptions,
) -> Result<(PolyMesh, usize), ModelError> {
    let base_width = f64::from(options.strand_width);
    let mut mesh = PolyMesh::default();
    let mut triangle_count = 0usize;

    for guide in guides {
        let pts = &guide.points;
        let frames = compute_guide_frames(pts, guide.outward_hint)?;
        let segs = pts.len() - 1;
        let strand_w = base_width * guide.width_scale;

        let mut rows: Vec<[VertexId; 3]> = Vec::with_capacity(pts.len());
        let mut v_coords: Vec<f32> = Vec::with_capacity(pts.len());
        for (i, (&p, frame)) in pts.iter().zip(&frames).enumerate() {
            let v_frac = i as f64 / segs as f64;
            let taper = if v_frac < 0.15 {
                lerp(0.86, 1.0, v_frac / 0.15)
            } else {
                let tail = (v_frac - 0.15) / 0.85;
                1.0 - 0.74 * tail * tail
            };
            let half_w = (0.5 * strand_w * taper).max(0.002);
            let arch_lift = 0.16 * half_w;
            let edge_drop = -0.05 * half_w;
            let center_p = add3(p, scale3(frame.normal, guide.layer_offset));

            let p_left = add3(
                center_p,
                add3(
                    scale3(frame.binormal, -half_w),
                    scale3(frame.normal, edge_drop),
                ),
            );
            let p_mid = add3(center_p, scale3(frame.normal, arch_lift));
            let p_right = add3(
                center_p,
                add3(
                    scale3(frame.binormal, half_w),
                    scale3(frame.normal, edge_drop),
                ),
            );

            let v_left = add_vertex(&mut mesh, to_f32_point(p_left)?)?;
            let v_mid = add_vertex(&mut mesh, to_f32_point(p_mid)?)?;
            let v_right = add_vertex(&mut mesh, to_f32_point(p_right)?)?;
            rows.push([v_left, v_mid, v_right]);
            v_coords.push(v_frac as f32);
        }

        for i in 0..segs {
            let v0 = v_coords[i];
            let v1 = v_coords[i + 1];
            let c0 = card_vertex_color(v0);
            let c1 = card_vertex_color(v1);
            let [l0, m0, r0] = rows[i];
            let [l1, m1, r1] = rows[i + 1];

            let f1 = add_face(
                &mut mesh,
                vec![l0, m0, m1],
                vec![[0.0, v0], [0.5, v0], [0.5, v1]],
                0,
            )?;
            mesh.game_attributes.colors.insert(f1, vec![c0, c0, c1]);

            let f2 = add_face(
                &mut mesh,
                vec![l0, m1, l1],
                vec![[0.0, v0], [0.5, v1], [0.0, v1]],
                0,
            )?;
            mesh.game_attributes.colors.insert(f2, vec![c0, c1, c1]);

            let f3 = add_face(
                &mut mesh,
                vec![m0, r0, r1],
                vec![[0.5, v0], [1.0, v0], [1.0, v1]],
                0,
            )?;
            mesh.game_attributes.colors.insert(f3, vec![c0, c0, c1]);

            let f4 = add_face(
                &mut mesh,
                vec![m0, r1, m1],
                vec![[0.5, v0], [1.0, v1], [0.5, v1]],
                0,
            )?;
            mesh.game_attributes.colors.insert(f4, vec![c0, c1, c1]);

            triangle_count += 4;
        }
    }

    rebuild_edges_with_boundary(&mut mesh)?;
    validate_topology(&mesh)?;
    Ok((mesh, triangle_count))
}

struct HairFiberSpec {
    u0: f64,
    tip_v: f64,
    half_w: f64,
    wave_amp: f64,
    wave_freq: f64,
    wave_phase: f64,
    shade: f64,
    sheen_v: f64,
}

#[derive(Clone, Copy, Default)]
struct HairRowSample {
    cx: f64,
    hw: f64,
    dv: f64,
    shade: f64,
    sheen_v: f64,
    t: f64,
}

struct HairRasterParams<'a> {
    res: usize,
    res_f: f64,
    aa: f64,
    seed: u64,
    base_col: [f64; 3],
    tip_col: [f64; 3],
    fibers: &'a [HairFiberSpec],
}

fn rasterize_hair_band(y_start: usize, params: &HairRasterParams<'_>, band_rgba: &mut [u8]) {
    let res = params.res;
    let res_f = params.res_f;
    let aa = params.aa;
    let row_stride = res * 4;
    let fiber_count = params.fibers.len().min(20);

    for (local_y, row_rgba) in band_rgba.chunks_exact_mut(row_stride).enumerate() {
        let py = y_start + local_y;
        // v = 0 at root (top of PNG), v = 1 at tip (bottom of PNG).
        let v = (py as f64 + 0.5) / res_f;

        let mut row_samples = [HairRowSample::default(); 20];
        for (slot, f) in row_samples.iter_mut().zip(&params.fibers[..fiber_count]) {
            let t = (v / f.tip_v).clamp(0.0, 1.0);
            let cx = f.u0 + f.wave_amp * (v * f.wave_freq + f.wave_phase).sin() * (0.25 + 0.75 * v);
            let taper = (1.0 - t).powf(0.75);
            *slot = HairRowSample {
                cx,
                hw: f.half_w * (0.10 + 0.90 * taper),
                dv: (v - f.tip_v).max(0.0),
                shade: f.shade,
                sheen_v: f.sheen_v,
                t,
            };
        }

        let root_band_hw = 0.36 * (1.0 - smoothstep(0.0, 0.45, v));
        let root_band_dv = (v - 0.32).max(0.0);

        for (px, dst) in row_rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let u = (px as f64 + 0.5) / res_f;

            let mut best_sdf = if root_band_hw > 0.02 {
                (u - 0.5).abs().hypot(root_band_dv) - root_band_hw
            } else {
                1e9
            };
            let mut best_shade = 0.94_f64;
            let mut best_sheen_v = 0.42_f64;
            let mut best_t = v;

            for sample in &row_samples[..fiber_count] {
                let dx = (u - sample.cx).abs();
                let d = dx.hypot(sample.dv) - sample.hw;
                if d < best_sdf {
                    best_sdf = d;
                    best_shade = sample.shade;
                    best_sheen_v = sample.sheen_v;
                    best_t = sample.t;
                }
            }

            let edge_fade = smoothstep(0.02, 0.08, u)
                * smoothstep(0.02, 0.08, 1.0 - u)
                * smoothstep(0.01, 0.06, 1.0 - v);

            let alpha_raw = smoothstep(aa, -aa, best_sdf) * edge_fade;
            let alpha_u8 = (alpha_raw * 255.0).round().clamp(0.0, 255.0) as u8;

            let streak = fbm_2d(u * 44.0, v * 4.5, params.seed);
            let micro = value_noise_2d(u * 96.0 + 3.1, v * 7.5 + 1.7, params.seed.wrapping_add(91));
            let color_t = (0.70 * v + 0.30 * best_t).clamp(0.0, 1.0);
            let mut rgb = lerp_rgb(params.base_col, params.tip_col, color_t);

            let root_ao = 0.72 + 0.28 * smoothstep(0.0, 0.28, v);
            let sheen_dist = ((v - best_sheen_v) / 0.14).abs();
            let sheen = (-sheen_dist * sheen_dist).exp() * 0.22 * (0.6 + 0.4 * streak);
            let grain = best_shade * root_ao * (0.82 + 0.26 * streak + 0.10 * micro);

            for ch in &mut rgb {
                *ch = (*ch * grain + sheen).clamp(0.0, 1.0);
            }
            dst[0] = (rgb[0] * 255.0).round() as u8;
            dst[1] = (rgb[1] * 255.0).round() as u8;
            dst[2] = (rgb[2] * 255.0).round() as u8;
            dst[3] = alpha_u8;
        }
    }
}

fn encode_rgba_png(resolution: u32, rgba: &[u8]) -> Result<Vec<u8>, ModelError> {
    let mut bytes = Vec::with_capacity((rgba.len() / 4).max(256));
    {
        let mut encoder = png::Encoder::new(&mut bytes, resolution, resolution);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder
            .write_header()
            .map_err(|e| invalid(format!("failed to write hair RGBA PNG header: {e}")))?;
        writer
            .write_image_data(rgba)
            .map_err(|e| invalid(format!("failed to encode hair RGBA PNG image: {e}")))?;
    }
    Ok(bytes)
}

fn synthesize_hair_rgba_png(
    resolution: u32,
    base_color: [f32; 3],
    tip_color: [f32; 3],
    seed: u64,
    style: HairStyle,
) -> Result<Vec<u8>, ModelError> {
    let res = resolution as usize;
    let res_f = f64::from(resolution);
    let aa = 1.25 / res_f;
    let mut rng = SplitMix64::new(seed ^ (style as u64 + 17).wrapping_mul(0x243f_6a88_85a3_08d3));

    let fiber_count = 16usize;
    let fibers: Vec<HairFiberSpec> = (0..fiber_count)
        .map(|i| {
            let frac = i as f64 / (fiber_count - 1) as f64;
            let centered = frac - 0.5;
            let u0 = 0.5 + centered * 0.72 + rng.range(-0.018, 0.018);
            let tip_v = (0.94 - 0.42 * centered.abs() + rng.range(-0.08, 0.05)).clamp(0.46, 0.96);
            let half_w = rng.range(0.032, 0.052) * (1.0 - 0.25 * centered.abs());
            let wave_amp = rng.range(0.008, 0.024);
            let wave_freq = rng.range(5.0, 9.0);
            let wave_phase = rng.range(0.0, TAU);
            let shade = rng.range(0.82, 1.18);
            let sheen_v = rng.range(0.28, 0.62);
            HairFiberSpec {
                u0,
                tip_v,
                half_w,
                wave_amp,
                wave_freq,
                wave_phase,
                shade,
                sheen_v,
            }
        })
        .collect();

    let params = HairRasterParams {
        res,
        res_f,
        aa,
        seed,
        base_col: base_color.map(f64::from),
        tip_col: tip_color.map(f64::from),
        fibers: &fibers,
    };

    let row_stride = res * 4;
    let mut rgba = vec![0u8; res * row_stride];
    let workers = if resolution >= 64 {
        std::thread::available_parallelism()
            .map_or(1, usize::from)
            .min(res)
            .min(8)
    } else {
        1
    };

    if workers <= 1 {
        rasterize_hair_band(0, &params, &mut rgba);
    } else {
        let rows_per_band = res.div_ceil(workers);
        let band_bytes = rows_per_band * row_stride;
        let mut bands = rgba.chunks_mut(band_bytes).enumerate();
        if let Some((_, first_band)) = bands.next() {
            let params_ref = &params;
            std::thread::scope(|scope| {
                let handles: Vec<_> = bands
                    .map(|(band_idx, band_rgba)| {
                        let y_start = band_idx * rows_per_band;
                        scope.spawn(move || rasterize_hair_band(y_start, params_ref, band_rgba))
                    })
                    .collect();
                rasterize_hair_band(0, params_ref, first_band);
                for h in handles {
                    h.join().expect("hair RGBA rasterizer worker panicked");
                }
            });
        }
    }

    encode_rgba_png(resolution, &rgba)
}

// ============================================================================
// StylizedClumps: Watertight Diamond-Section Locks with Guaranteed Clearance
// ============================================================================

fn guide_aabb(pts: &[[f64; 3]]) -> ([f64; 3], [f64; 3]) {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for p in pts {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    (lo, hi)
}

fn aabbs_within(a: ([f64; 3], [f64; 3]), b: ([f64; 3], [f64; 3]), margin: f64) -> bool {
    (0..3).all(|k| a.0[k] - margin <= b.1[k] && b.0[k] - margin <= a.1[k])
}

/// Symmetrically separate close guide polylines (keeping snapped roots on the target surface) so
/// swept solid clumps maintain healthy cross-sections and guaranteed zero inter-strand contact.
fn separate_clump_guides(
    guides: &mut [StrandGuide],
    desired_half_width: f64,
    surface: Option<&TargetSurfaceIndex>,
    snap_offset: f64,
) {
    let target_sep = (desired_half_width * 0.85).clamp(0.008, 0.035);
    let n_guides = guides.len();
    if n_guides < 2 {
        return;
    }

    for _iter in 0..20 {
        let aabbs: Vec<_> = guides.iter().map(|g| guide_aabb(&g.points)).collect();
        let mut strand_deltas: Vec<[f64; 3]> = vec![[0.0; 3]; n_guides];
        let mut strand_hits: Vec<usize> = vec![0; n_guides];
        let mut any_push = false;

        for a in 0..n_guides {
            for b in (a + 1)..n_guides {
                if !aabbs_within(aabbs[a], aabbs[b], target_sep) {
                    continue;
                }
                let pts_a = &guides[a].points;
                let pts_b = &guides[b].points;
                let mut best_d2 = target_sep * target_sep;
                let mut best_pa = pts_a[0];
                let mut best_q = pts_b[0];
                let mut hit = false;
                for &pa in pts_a {
                    for seg in pts_b.windows(2) {
                        let (q, _) = closest_point_on_segment(pa, seg[0], seg[1]);
                        let d2 = dist_sq3(pa, q);
                        if d2 < best_d2 {
                            best_d2 = d2;
                            best_pa = pa;
                            best_q = q;
                            hit = true;
                        }
                    }
                }
                if hit {
                    let d = best_d2.sqrt();
                    let overlap = target_sep - d;
                    let dir = if d > 1e-8 {
                        scale3(sub3(best_pa, best_q), 1.0 / d)
                    } else {
                        let angle = ((a * 53 + b * 29) % 360) as f64 * (PI / 180.0);
                        [angle.cos(), angle.sin(), 0.25]
                    };
                    let dir = normalize3_or(dir, [1.0, 0.0, 0.0]);
                    let push = scale3(dir, overlap * 0.45);
                    strand_deltas[a] = add3(strand_deltas[a], push);
                    strand_hits[a] += 1;
                    strand_deltas[b] = sub3(strand_deltas[b], push);
                    strand_hits[b] += 1;
                    any_push = true;
                }
            }
        }

        if !any_push {
            break;
        }
        let body_clear = snap_offset + 0.004;
        for (g_idx, guide) in guides.iter_mut().enumerate() {
            let hits = strand_hits[g_idx];
            if hits == 0 {
                continue;
            }
            let d = scale3(strand_deltas[g_idx], 1.0 / (hits as f64));
            if dot(d, d) <= 1e-18 {
                continue;
            }
            // Shift the whole lock coherently so short strands never fold or kink into hairpins.
            if let Some(surf) = surface {
                let p0 = guide.points[0];
                let (_, n0, _) = surf.closest_point(p0);
                let tangent_d = sub3(d, scale3(n0, dot(d, n0)));
                let (q0, n_new, _) = surf.closest_point(add3(p0, tangent_d));
                let new_p0 = add3(q0, scale3(n_new, snap_offset));
                let actual_shift = sub3(new_p0, p0);
                guide.points[0] = new_p0;
                for p in guide.points.iter_mut().skip(1) {
                    let moved = add3(*p, actual_shift);
                    let (q, n, _) = surf.closest_point(moved);
                    if dot(sub3(moved, q), n) < body_clear {
                        *p = add3(q, scale3(n, body_clear));
                    } else {
                        *p = moved;
                    }
                }
            } else {
                for p in &mut guide.points {
                    *p = add3(*p, d);
                }
            }
            sanitize_guide_points(guide);
        }
    }
}

fn build_stylized_clumps_mesh(
    guides: &mut [StrandGuide],
    options: &HairOptions,
    surface: Option<&TargetSurfaceIndex>,
) -> Result<(PolyMesh, usize), ModelError> {
    let base_width = f64::from(options.strand_width);
    let snap_offset = f64::from(options.snap_offset);

    separate_clump_guides(guides, 0.5 * base_width, surface, snap_offset);

    let n_guides = guides.len();
    let aabbs: Vec<_> = guides.iter().map(|g| guide_aabb(&g.points)).collect();

    // Compute exact segment-to-segment minimum distance for every segment across all strands
    // (and non-adjacent segments within the same strand) to guarantee zero self-intersections.
    let mut seg_clearances: Vec<Vec<f64>> = guides
        .iter()
        .map(|g| vec![f64::INFINITY; g.points.len().saturating_sub(1)])
        .collect();

    for a in 0..n_guides {
        let pts_a = &guides[a].points;
        let segs_a = pts_a.len() - 1;
        for i in 0..segs_a {
            for j in (i + 2)..segs_a {
                let d = segment_distance_sq(pts_a[i], pts_a[i + 1], pts_a[j], pts_a[j + 1]).sqrt();
                if d < seg_clearances[a][i] {
                    seg_clearances[a][i] = d;
                }
                if d < seg_clearances[a][j] {
                    seg_clearances[a][j] = d;
                }
            }
        }
        for b in (a + 1)..n_guides {
            let max_query = base_width * 2.0;
            if !aabbs_within(aabbs[a], aabbs[b], max_query) {
                continue;
            }
            let pts_b = &guides[b].points;
            let segs_b = pts_b.len() - 1;
            for i in 0..segs_a {
                for j in 0..segs_b {
                    let d =
                        segment_distance_sq(pts_a[i], pts_a[i + 1], pts_b[j], pts_b[j + 1]).sqrt();
                    if d < seg_clearances[a][i] {
                        seg_clearances[a][i] = d;
                    }
                    if d < seg_clearances[b][j] {
                        seg_clearances[b][j] = d;
                    }
                }
            }
        }
    }

    let mut mesh = PolyMesh::default();
    let mut triangle_count = 0usize;

    for (g_idx, guide) in guides.iter().enumerate() {
        let pts = &guide.points;
        let segs = pts.len() - 1;
        let frames = compute_guide_frames(pts, guide.outward_hint)?;
        let strand_w = base_width * guide.width_scale;

        let mut seg_lens = Vec::with_capacity(segs);
        let mut seg_dirs = Vec::with_capacity(segs);
        for seg in pts.windows(2) {
            let d = sub3(seg[1], seg[0]);
            let len = norm3(d);
            if !len.is_finite() || len <= 1e-6 {
                return Err(invalid("hair clump guide contains collapsed segment"));
            }
            seg_lens.push(len);
            seg_dirs.push(scale3(d, 1.0 / len));
        }

        // Build 4-sided diamond rings for stations 0..segs (station `segs` is the pointed tip apex).
        let mut rings: Vec<[VertexId; 4]> = Vec::with_capacity(segs);
        let mut ring_v: Vec<f32> = Vec::with_capacity(segs);
        let mut root_max_r = 0.0_f64;

        for i in 0..segs {
            let t = i as f64 / segs as f64;
            let v_uv = (0.04 + 0.96 * t) as f32;
            let width_profile = if t < 0.18 {
                lerp(0.82, 1.0, t / 0.18)
            } else {
                let tail = (t - 0.18) / 0.82;
                (1.0 - 0.82 * tail * tail).max(0.18)
            };
            let mut rx = 0.44 * strand_w * width_profile;
            let mut ry = 0.24 * strand_w * width_profile;

            let seg_clear = if i == 0 {
                seg_clearances[g_idx][0]
            } else {
                seg_clearances[g_idx][i - 1].min(seg_clearances[g_idx][i])
            };
            let miter_bound = if i == 0 {
                0.38 * seg_lens[0]
            } else {
                let cos_ang = dot(seg_dirs[i - 1], seg_dirs[i]).clamp(-1.0, 1.0);
                let tan_half = (0.5 * cos_ang.acos()).tan();
                let min_len = seg_lens[i - 1].min(seg_lens[i]);
                if tan_half > 1e-4 {
                    (0.32 * min_len / tan_half).min(0.42 * min_len)
                } else {
                    0.42 * min_len
                }
            };
            let safe_r = (0.36 * seg_clear).min(miter_bound).max(1e-4);
            let cur_r = rx.max(ry);
            if cur_r > safe_r {
                let s = safe_r / cur_r;
                rx *= s;
                ry *= s;
            }
            rx = rx.max(safe_r.min(2e-4));
            ry = ry.max((0.6 * safe_r).min(1.5e-4));
            if i == 0 {
                root_max_r = rx.max(ry);
            }

            let p = pts[i];
            let f = &frames[i];
            let corners = [
                add3(p, scale3(f.binormal, rx)),
                add3(p, scale3(f.normal, ry)),
                add3(p, scale3(f.binormal, -rx)),
                add3(p, scale3(f.normal, -ry)),
            ];
            let mut ring = [VertexId(0); 4];
            for (slot, c) in ring.iter_mut().zip(corners) {
                *slot = add_vertex(&mut mesh, to_f32_point(c)?)?;
            }
            rings.push(ring);
            ring_v.push(v_uv);
        }

        // Closed root cap apex recessed slightly behind ring 0 along -tangent.
        let cap_depth = (0.35 * root_max_r)
            .min(0.28 * seg_lens[0])
            .min(0.22 * seg_clearances[g_idx][0])
            .max(1e-4);
        let root_apex_p = sub3(pts[0], scale3(frames[0].tangent, cap_depth));
        let root_apex = add_vertex(&mut mesh, to_f32_point(root_apex_p)?)?;
        let tip_apex = add_vertex(&mut mesh, to_f32_point(pts[segs])?)?;

        let u_steps = [0.0_f32, 0.25, 0.5, 0.75, 1.0];
        let c_root = clump_vertex_color(options.base_color, options.tip_color, 0.0);
        let c_tip = clump_vertex_color(options.base_color, options.tip_color, 1.0);

        // Root cap (4 triangles, outward normal pointing along -T).
        let c_ring0 = clump_vertex_color(options.base_color, options.tip_color, ring_v[0]);
        for j in 0..4 {
            let jn = (j + 1) % 4;
            let ua = u_steps[j];
            let ub = u_steps[j + 1];
            let um = 0.5 * (ua + ub);
            let f = add_face(
                &mut mesh,
                vec![rings[0][j], rings[0][jn], root_apex],
                vec![[ua, ring_v[0]], [ub, ring_v[0]], [um, 0.0]],
                0,
            )?;
            mesh.game_attributes
                .colors
                .insert(f, vec![c_ring0, c_ring0, c_root]);
            triangle_count += 1;
        }

        // Tapered 4-sided lock body segments (0..segs-1).
        for i in 0..(segs - 1) {
            let va = ring_v[i];
            let vb = ring_v[i + 1];
            let ca = clump_vertex_color(options.base_color, options.tip_color, va);
            let cb = clump_vertex_color(options.base_color, options.tip_color, vb);
            for j in 0..4 {
                let jn = (j + 1) % 4;
                let ua = u_steps[j];
                let ub = u_steps[j + 1];
                let a = rings[i][j];
                let b = rings[i][jn];
                let c = rings[i + 1][jn];
                let d = rings[i + 1][j];

                let f1 = add_face(
                    &mut mesh,
                    vec![a, d, c],
                    vec![[ua, va], [ua, vb], [ub, vb]],
                    0,
                )?;
                mesh.game_attributes.colors.insert(f1, vec![ca, cb, cb]);

                let f2 = add_face(
                    &mut mesh,
                    vec![a, c, b],
                    vec![[ua, va], [ub, vb], [ub, va]],
                    0,
                )?;
                mesh.game_attributes.colors.insert(f2, vec![ca, cb, ca]);

                triangle_count += 2;
            }
        }

        // Pointed tip cap (4 triangles converging cleanly to tip_apex).
        let last = segs - 1;
        let v_last = ring_v[last];
        let c_last = clump_vertex_color(options.base_color, options.tip_color, v_last);
        for j in 0..4 {
            let jn = (j + 1) % 4;
            let ua = u_steps[j];
            let ub = u_steps[j + 1];
            let um = 0.5 * (ua + ub);
            let f = add_face(
                &mut mesh,
                vec![rings[last][j], tip_apex, rings[last][jn]],
                vec![[ua, v_last], [um, 1.0], [ub, v_last]],
                0,
            )?;
            mesh.game_attributes
                .colors
                .insert(f, vec![c_last, c_tip, c_last]);
            triangle_count += 1;
        }
    }

    rebuild_edges_with_boundary(&mut mesh)?;
    validate(&mesh)?;
    Ok((mesh, triangle_count))
}

/// Build procedural character hair, beard, eyebrows, or fur geometry with root-to-tip UV0,
/// linear root-occlusion → tip-highlight `COLOR_0`, PBR material, and optional RGBA PNG alpha card.
pub fn build_character_hair(
    options: &HairOptions,
    target_surface: Option<&PolyMesh>,
) -> Result<HairAsset, ModelError> {
    if options.head_center.iter().any(|v| !v.is_finite()) {
        return Err(invalid("hair head_center must be finite"));
    }
    if !options.head_radius.is_finite() || options.head_radius <= 1e-4 {
        return Err(invalid("hair head_radius must be finite and positive"));
    }
    if options.custom_guides.is_empty() && !(1..=128).contains(&options.strand_count) {
        return Err(invalid("hair strand_count must be in 1..=128"));
    }
    if !options.strand_length.is_finite() || options.strand_length <= 1e-4 {
        return Err(invalid("hair strand_length must be finite and positive"));
    }
    if !options.strand_width.is_finite() || options.strand_width <= 1e-4 {
        return Err(invalid("hair strand_width must be finite and positive"));
    }
    if !(2..=24).contains(&options.segments_per_strand) {
        return Err(invalid("hair segments_per_strand must be in 2..=24"));
    }
    if !options.curl.is_finite() || !(0.0..=2.0).contains(&options.curl) {
        return Err(invalid("hair curl must be finite in 0.0..=2.0"));
    }
    if !options.gravity.is_finite() || !(0.0..=2.0).contains(&options.gravity) {
        return Err(invalid("hair gravity must be finite in 0.0..=2.0"));
    }
    if options
        .base_color
        .iter()
        .chain(&options.tip_color)
        .any(|c| !c.is_finite() || !(0.0..=1.0).contains(c))
    {
        return Err(invalid(
            "hair base_color and tip_color channels must be finite in 0.0..=1.0",
        ));
    }
    if !(32..=512).contains(&options.texture_resolution) {
        return Err(invalid("hair texture_resolution must be in 32..=512"));
    }
    if !options.snap_offset.is_finite() || options.snap_offset < 0.0 {
        return Err(invalid("hair snap_offset must be finite and >= 0.0"));
    }

    let surface_index = match target_surface {
        Some(surface) => Some(TargetSurfaceIndex::from_mesh(surface)?),
        None => None,
    };
    let snapped_to_surface = surface_index.is_some();

    let mut guides = build_procedural_guides(options, surface_index.as_ref())?;
    let strand_count = guides.len();

    match options.geometry_mode {
        HairGeometryMode::AlphaCards => {
            let (mesh, triangle_count) = build_alpha_cards_mesh(&guides, options)?;
            let png_bytes = synthesize_hair_rgba_png(
                options.texture_resolution,
                options.base_color,
                options.tip_color,
                options.seed,
                options.style,
            )?;
            let slug = options.style.as_str();
            let texture_uri = format!("hair_{slug}_cards.png");
            let material = export::Material {
                name: Some(format!("hair_{slug}_cards")),
                base_color: [1.0, 1.0, 1.0, 1.0],
                metallic: 0.0,
                roughness: 0.58,
                double_sided: true,
                alpha_mode: Some(export::AlphaMode::Mask),
                alpha_cutoff: 0.45,
                base_color_texture: Some(export::TextureReference {
                    uri: texture_uri.clone(),
                    tex_coord: 0,
                }),
                ..export::Material::default()
            };
            let mut embedded_textures = export::EmbeddedTextures::new();
            embedded_textures.insert(texture_uri, png_bytes);

            Ok(HairAsset {
                mesh,
                material,
                embedded_textures,
                style: options.style,
                geometry_mode: options.geometry_mode,
                strand_count,
                triangle_count,
                is_alpha_masked: true,
                snapped_to_surface,
            })
        }
        HairGeometryMode::StylizedClumps => {
            let (mesh, triangle_count) =
                build_stylized_clumps_mesh(&mut guides, options, surface_index.as_ref())?;
            let slug = options.style.as_str();
            let material = export::Material {
                name: Some(format!("hair_{slug}_clumps")),
                base_color: [1.0, 1.0, 1.0, 1.0],
                metallic: 0.0,
                roughness: 0.52,
                double_sided: false,
                alpha_mode: Some(export::AlphaMode::Opaque),
                alpha_cutoff: 0.5,
                base_color_texture: None,
                ..export::Material::default()
            };
            Ok(HairAsset {
                mesh,
                material,
                embedded_textures: export::EmbeddedTextures::new(),
                style: options.style,
                geometry_mode: options.geometry_mode,
                strand_count,
                triangle_count,
                is_alpha_masked: false,
                snapped_to_surface,
            })
        }
    }
}

// ============================================================================
// 2. Symmetry Mirror-Weld Modeling (`mirror_weld_mesh`)
// ============================================================================

#[derive(Clone, Copy, PartialEq, Eq)]
enum PlaneSide {
    Kept,
    OnPlane,
    Opposite,
}

#[derive(Clone)]
struct ClippedCorner {
    vertex: VertexId,
    uv: [f32; 2],
    color: Option<[f32; 4]>,
    uv1: Option<[f32; 2]>,
}

fn lerp_f32_2(a: [f32; 2], b: [f32; 2], t: f64) -> [f32; 2] {
    [
        (f64::from(a[0]) + (f64::from(b[0]) - f64::from(a[0])) * t) as f32,
        (f64::from(a[1]) + (f64::from(b[1]) - f64::from(a[1])) * t) as f32,
    ]
}

fn lerp_f32_4(a: [f32; 4], b: [f32; 4], t: f64) -> [f32; 4] {
    [
        (f64::from(a[0]) + (f64::from(b[0]) - f64::from(a[0])) * t).clamp(0.0, 1.0) as f32,
        (f64::from(a[1]) + (f64::from(b[1]) - f64::from(a[1])) * t).clamp(0.0, 1.0) as f32,
        (f64::from(a[2]) + (f64::from(b[2]) - f64::from(a[2])) * t).clamp(0.0, 1.0) as f32,
        (f64::from(a[3]) + (f64::from(b[3]) - f64::from(a[3])) * t).clamp(0.0, 1.0) as f32,
    ]
}

#[inline]
fn canonical_zero(v: f32) -> f32 {
    if v == 0.0 { 0.0 } else { v }
}

fn mirror_point(mut p: [f32; 3], axis_idx: usize) -> [f32; 3] {
    p[axis_idx] = canonical_zero(-p[axis_idx]);
    p
}

fn snap_point_to_plane(mut p: [f32; 3], axis_idx: usize) -> [f32; 3] {
    p[axis_idx] = 0.0;
    p
}

fn quad_is_nonplanar(mesh: &PolyMesh, verts: &[VertexId]) -> bool {
    if verts.len() != 4 {
        return false;
    }
    let p: [[f32; 3]; 4] = [
        mesh.vertices[&verts[0]],
        mesh.vertices[&verts[1]],
        mesh.vertices[&verts[2]],
        mesh.vertices[&verts[3]],
    ];
    let origin = p[0];
    let d1 = sub(p[1], origin);
    let d2 = sub(p[2], origin);
    let d3 = sub(p[3], origin);
    let n1 = cross(d1, d2);
    let n2 = cross(d2, d3);
    let normal = [n1[0] + n2[0], n1[1] + n2[1], n1[2] + n2[2]];
    let len = dot(normal, normal).sqrt();
    if !len.is_finite() || len <= 1e-20 {
        return true;
    }
    let n = normal.map(|x| x / len);
    let extent = dot(d1, d1)
        .sqrt()
        .max(dot(d2, d2).sqrt())
        .max(dot(d3, d3).sqrt());
    let limit = extent.max(1e-20) * 1e-5;
    dot(d1, n).abs() > limit || dot(d2, n).abs() > limit || dot(d3, n).abs() > limit
}

/// Mirror a mesh across the cardinal symmetry plane (`axis == 0.0`), welding vertices lying on
/// the symmetry plane, automatically removing coplanar interior center-cap faces, and preserving
/// outward normals, materials, UVs, `COLOR_0`, and `uv1`.
pub fn mirror_weld_mesh(
    source: &PolyMesh,
    options: &MirrorWeldOptions,
) -> Result<MirrorWeldReport, ModelError> {
    if !options.weld_tolerance.is_finite() || options.weld_tolerance < 0.0 {
        return Err(invalid(
            "mirror_weld_mesh weld_tolerance must be finite and >= 0.0",
        ));
    }
    if source.faces.is_empty() {
        return Err(invalid(
            "mirror_weld_mesh requires at least one source face",
        ));
    }
    validate_topology(source)?;

    for face in source.faces.values() {
        if !face.hole_starts.is_empty() || !face.hole_names.is_empty() {
            return Err(unsupported(
                "mirror_weld_mesh requires unholed polygon faces",
            ));
        }
    }

    let axis_idx = options.axis.index();
    let tol = f64::from(options.weld_tolerance);

    // Determine effective retained side: if all source vertices already lie strictly on one side
    // of the mirror plane (within tolerance), mirror that side cleanly regardless of `keep_positive`.
    let mut has_pos = false;
    let mut has_neg = false;
    for p in source.vertices.values() {
        let c = f64::from(p[axis_idx]);
        if c > tol {
            has_pos = true;
        } else if c < -tol {
            has_neg = true;
        }
    }
    if !has_pos && !has_neg {
        return Err(invalid(
            "mirror_weld_mesh source lies entirely within weld_tolerance of the symmetry plane",
        ));
    }
    let keep_sign = if has_pos && !has_neg {
        1.0_f64
    } else if has_neg && !has_pos {
        -1.0_f64
    } else if options.keep_positive {
        1.0_f64
    } else {
        -1.0_f64
    };

    let mut vert_side: BTreeMap<VertexId, PlaneSide> = BTreeMap::new();
    for (&vid, &p) in &source.vertices {
        let signed = f64::from(p[axis_idx]) * keep_sign;
        let side = if signed.abs() <= tol {
            PlaneSide::OnPlane
        } else if signed > 0.0 {
            PlaneSide::Kept
        } else {
            PlaneSide::Opposite
        };
        vert_side.insert(vid, side);
    }

    let mut out = PolyMesh::default();
    let mut kept_v_map: BTreeMap<VertexId, VertexId> = BTreeMap::new();
    let mut center_vertices: BTreeSet<VertexId> = BTreeSet::new();
    let mut clipped_edge_verts: BTreeMap<[VertexId; 2], VertexId> = BTreeMap::new();
    let mut retained_faces: Vec<FaceId> = Vec::new();

    let get_or_insert_source_v = |out: &mut PolyMesh,
                                  kept_v_map: &mut BTreeMap<VertexId, VertexId>,
                                  center_vertices: &mut BTreeSet<VertexId>,
                                  vid: VertexId|
     -> Result<VertexId, ModelError> {
        if let Some(&mapped) = kept_v_map.get(&vid) {
            return Ok(mapped);
        }
        let raw_p = source.vertices[&vid];
        let is_center = vert_side[&vid] == PlaneSide::OnPlane;
        let pos = if is_center {
            snap_point_to_plane(raw_p, axis_idx)
        } else {
            raw_p
        };
        let new_v = add_vertex(out, pos)?;
        kept_v_map.insert(vid, new_v);
        if is_center {
            center_vertices.insert(new_v);
        }
        Ok(new_v)
    };

    for (&fid, face) in &source.faces {
        let mut kept_cnt = 0usize;
        let mut opp_cnt = 0usize;
        for &v in &face.vertices {
            match vert_side[&v] {
                PlaneSide::Kept => kept_cnt += 1,
                PlaneSide::Opposite => opp_cnt += 1,
                PlaneSide::OnPlane => {}
            }
        }

        // Remove coplanar center-cap faces lying directly on the symmetry plane so welding produces
        // a watertight manifold without internal walls.
        if kept_cnt == 0 && opp_cnt == 0 {
            continue;
        }

        if options.clip_center {
            if kept_cnt == 0 {
                continue;
            }

            let src_colors = source.game_attributes.colors.get(&fid);
            let src_uv1 = source.game_attributes.uv1.get(&fid);

            if opp_cnt == 0 {
                let mut new_verts = Vec::with_capacity(face.vertices.len());
                for &v in &face.vertices {
                    new_verts.push(get_or_insert_source_v(
                        &mut out,
                        &mut kept_v_map,
                        &mut center_vertices,
                        v,
                    )?);
                }
                let new_fid = FaceId(alloc(&mut out)?);
                let mut new_face = face.clone();
                new_face.vertices = new_verts;
                if new_face.vertices.len() == 4
                    && new_face.quad_diagonal.is_none()
                    && quad_is_nonplanar(&out, &new_face.vertices)
                {
                    new_face.quad_diagonal = Some(QuadDiagonal::ZeroTwo);
                }
                out.faces.insert(new_fid, new_face);
                if let Some(cols) = src_colors {
                    out.game_attributes.colors.insert(new_fid, cols.clone());
                }
                if let Some(uv1) = src_uv1 {
                    out.game_attributes.uv1.insert(new_fid, uv1.clone());
                }
                retained_faces.push(new_fid);
            } else {
                // Face straddles the symmetry plane: clip polygon against `signed >= 0.0` using
                // shared edge-keyed plane intersection vertices so adjacent faces stay conformal.
                let n = face.vertices.len();
                let mut clipped: Vec<ClippedCorner> = Vec::with_capacity(n + 2);
                for i in 0..n {
                    let j = (i + 1) % n;
                    let va = face.vertices[i];
                    let vb = face.vertices[j];
                    let sa = vert_side[&va];
                    let sb = vert_side[&vb];

                    if sa != PlaneSide::Opposite {
                        let mapped_a = get_or_insert_source_v(
                            &mut out,
                            &mut kept_v_map,
                            &mut center_vertices,
                            va,
                        )?;
                        clipped.push(ClippedCorner {
                            vertex: mapped_a,
                            uv: face.corner_uvs[i],
                            color: src_colors.map(|c| c[i]),
                            uv1: src_uv1.map(|u| u[i]),
                        });
                    }
                    if (sa == PlaneSide::Kept && sb == PlaneSide::Opposite)
                        || (sa == PlaneSide::Opposite && sb == PlaneSide::Kept)
                    {
                        let pa = source.vertices[&va];
                        let pb = source.vertices[&vb];
                        let da = f64::from(pa[axis_idx]);
                        let db = f64::from(pb[axis_idx]);
                        let t = (da / (da - db)).clamp(0.0, 1.0);
                        let edge_key = key([va, vb]);
                        let cut_v = if let Some(&existing) = clipped_edge_verts.get(&edge_key) {
                            existing
                        } else {
                            let mut cut_p = [
                                (f64::from(pa[0]) + (f64::from(pb[0]) - f64::from(pa[0])) * t)
                                    as f32,
                                (f64::from(pa[1]) + (f64::from(pb[1]) - f64::from(pa[1])) * t)
                                    as f32,
                                (f64::from(pa[2]) + (f64::from(pb[2]) - f64::from(pa[2])) * t)
                                    as f32,
                            ];
                            cut_p[axis_idx] = 0.0;
                            let v_id = add_vertex(&mut out, cut_p)?;
                            clipped_edge_verts.insert(edge_key, v_id);
                            center_vertices.insert(v_id);
                            v_id
                        };
                        clipped.push(ClippedCorner {
                            vertex: cut_v,
                            uv: lerp_f32_2(face.corner_uvs[i], face.corner_uvs[j], t),
                            color: src_colors.map(|c| lerp_f32_4(c[i], c[j], t)),
                            uv1: src_uv1.map(|u| lerp_f32_2(u[i], u[j], t)),
                        });
                    }
                }

                let mut dedup: Vec<ClippedCorner> = Vec::with_capacity(clipped.len());
                for c in clipped {
                    if dedup.last().is_none_or(|prev| prev.vertex != c.vertex) {
                        dedup.push(c);
                    }
                }
                if dedup.len() > 1 && dedup.first().unwrap().vertex == dedup.last().unwrap().vertex
                {
                    dedup.pop();
                }
                if dedup.len() < 3 {
                    continue;
                }

                let new_verts: Vec<VertexId> = dedup.iter().map(|c| c.vertex).collect();
                let new_uvs: Vec<[f32; 2]> = dedup.iter().map(|c| c.uv).collect();
                let quad_diagonal = if new_verts.len() == 4 && quad_is_nonplanar(&out, &new_verts) {
                    Some(QuadDiagonal::ZeroTwo)
                } else {
                    None
                };
                let new_fid = FaceId(alloc(&mut out)?);
                out.faces.insert(
                    new_fid,
                    PolyFace {
                        quad_diagonal,
                        shading: face.shading,
                        vertices: new_verts,
                        corner_uvs: new_uvs,
                        material: face.material,
                        hole_starts: Vec::new(),
                        hole_names: Vec::new(),
                    },
                );
                if src_colors.is_some() {
                    out.game_attributes
                        .colors
                        .insert(new_fid, dedup.iter().map(|c| c.color.unwrap()).collect());
                }
                if src_uv1.is_some() {
                    out.game_attributes
                        .uv1
                        .insert(new_fid, dedup.iter().map(|c| c.uv1.unwrap()).collect());
                }
                retained_faces.push(new_fid);
            }
        } else {
            let src_colors = source.game_attributes.colors.get(&fid);
            let src_uv1 = source.game_attributes.uv1.get(&fid);
            let mut new_verts = Vec::with_capacity(face.vertices.len());
            for &v in &face.vertices {
                new_verts.push(get_or_insert_source_v(
                    &mut out,
                    &mut kept_v_map,
                    &mut center_vertices,
                    v,
                )?);
            }
            let new_fid = FaceId(alloc(&mut out)?);
            let mut new_face = face.clone();
            new_face.vertices = new_verts;
            if new_face.vertices.len() == 4
                && new_face.quad_diagonal.is_none()
                && quad_is_nonplanar(&out, &new_face.vertices)
            {
                new_face.quad_diagonal = Some(QuadDiagonal::ZeroTwo);
            }
            out.faces.insert(new_fid, new_face);
            if let Some(cols) = src_colors {
                out.game_attributes.colors.insert(new_fid, cols.clone());
            }
            if let Some(uv1) = src_uv1 {
                out.game_attributes.uv1.insert(new_fid, uv1.clone());
            }
            retained_faces.push(new_fid);
        }
    }

    if retained_faces.is_empty() {
        return Err(invalid(
            "mirror_weld_mesh retained zero source faces on the selected side",
        ));
    }

    let retained_verts: Vec<VertexId> = out.vertices.keys().copied().collect();
    let mut mirror_v_map: BTreeMap<VertexId, VertexId> = BTreeMap::new();
    let mut welded_center_vertices = 0usize;
    for vid in retained_verts {
        if center_vertices.contains(&vid) {
            mirror_v_map.insert(vid, vid);
            welded_center_vertices += 1;
        } else {
            let mirrored_p = mirror_point(out.vertices[&vid], axis_idx);
            let twin = add_vertex(&mut out, mirrored_p)?;
            mirror_v_map.insert(vid, twin);
        }
    }

    let source_faces = retained_faces.len();
    let mut mirrored_faces = 0usize;
    for &fid in &retained_faces {
        let orig = out.faces[&fid].clone();
        let mir_verts: Vec<VertexId> = orig
            .vertices
            .iter()
            .rev()
            .map(|v| mirror_v_map[v])
            .collect();
        let mut mir_uvs: Vec<[f32; 2]> = orig.corner_uvs.iter().rev().copied().collect();
        if options.offset_mirrored_uv {
            for uv in &mut mir_uvs {
                uv[0] += 0.5;
            }
        }
        let mir_diag = orig.quad_diagonal.map(|d| match d {
            QuadDiagonal::ZeroTwo => QuadDiagonal::OneThree,
            QuadDiagonal::OneThree => QuadDiagonal::ZeroTwo,
        });
        let quad_diagonal =
            if mir_diag.is_none() && mir_verts.len() == 4 && quad_is_nonplanar(&out, &mir_verts) {
                Some(QuadDiagonal::OneThree)
            } else {
                mir_diag
            };
        let mir_fid = FaceId(alloc(&mut out)?);
        out.faces.insert(
            mir_fid,
            PolyFace {
                quad_diagonal,
                shading: orig.shading,
                vertices: mir_verts,
                corner_uvs: mir_uvs,
                material: orig.material,
                hole_starts: Vec::new(),
                hole_names: Vec::new(),
            },
        );
        if let Some(cols) = out.game_attributes.colors.get(&fid).cloned() {
            let mut rev_cols = cols;
            rev_cols.reverse();
            out.game_attributes.colors.insert(mir_fid, rev_cols);
        }
        if let Some(uv1) = out.game_attributes.uv1.get(&fid).cloned() {
            let mut rev_uv1 = uv1;
            rev_uv1.reverse();
            if options.offset_mirrored_uv {
                for uv in &mut rev_uv1 {
                    uv[0] += 0.5;
                }
            }
            out.game_attributes.uv1.insert(mir_fid, rev_uv1);
        }
        mirrored_faces += 1;
    }

    let mut edge_meta: BTreeMap<[VertexId; 2], (bool, f32)> = BTreeMap::new();
    for e in source.edges.values() {
        if let (Some(&ka), Some(&kb)) = (
            kept_v_map.get(&e.vertices[0]),
            kept_v_map.get(&e.vertices[1]),
        ) && ka != kb
        {
            let kept_pair = key([ka, kb]);
            let entry = edge_meta.entry(kept_pair).or_default();
            entry.0 |= e.seam;
            entry.1 = entry.1.max(e.crease);

            let mir_pair = key([mirror_v_map[&ka], mirror_v_map[&kb]]);
            let m_entry = edge_meta.entry(mir_pair).or_default();
            m_entry.0 |= e.seam;
            m_entry.1 = m_entry.1.max(e.crease);
        }
    }

    prune(&mut out);
    rebuild_edges_with_boundary(&mut out)?;
    for e in out.edges.values_mut() {
        if let Some(&(seam, crease)) = edge_meta.get(&key(e.vertices)) {
            e.seam = seam;
            e.crease = crease;
        }
    }

    validate(&out)?;
    let incidence = counts(&out)?;
    let closed_manifold = !out.faces.is_empty() && incidence.values().all(|&c| c == 2);

    Ok(MirrorWeldReport {
        mesh: out,
        source_faces,
        mirrored_faces,
        welded_center_vertices,
        closed_manifold,
    })
}

// ============================================================================
// Unit Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    fn translate_mesh(mesh: &mut PolyMesh, delta: [f32; 3]) {
        for p in mesh.vertices.values_mut() {
            p[0] += delta[0];
            p[1] += delta[1];
            p[2] += delta[2];
        }
    }

    fn make_box_at(size: [f32; 3], center: [f32; 3]) -> PolyMesh {
        let mut mesh = PolyMesh::default();
        primitive_mesh(&mut mesh, &Primitive::Box { size }).expect("box primitive builds");
        translate_mesh(&mut mesh, center);
        rebuild_edges_with_boundary(&mut mesh).expect("box edges rebuild");
        validate(&mesh).expect("box validates");
        mesh
    }

    fn make_head_sphere(center: [f32; 3], radius: f32) -> PolyMesh {
        let mut mesh = PolyMesh::default();
        primitive_mesh(
            &mut mesh,
            &Primitive::Sphere {
                radius,
                segments: 16,
                rings: 12,
            },
        )
        .expect("head sphere builds");
        translate_mesh(&mut mesh, center);
        rebuild_edges_with_boundary(&mut mesh).expect("sphere edges rebuild");
        validate(&mesh).expect("head sphere validates");
        mesh
    }

    #[test]
    fn hair_alpha_cards_all_styles_produce_valid_masked_rgba_and_vcolors() {
        let all_styles = [
            HairStyle::ShortCrop,
            HairStyle::SweptBack,
            HairStyle::Ponytail,
            HairStyle::Braid,
            HairStyle::Mohawk,
            HairStyle::Beard,
            HairStyle::Eyebrows,
            HairStyle::FurCollar,
            HairStyle::ShoulderPelt,
        ];

        for style in all_styles {
            let opts = HairOptions {
                style,
                geometry_mode: HairGeometryMode::AlphaCards,
                strand_count: 14,
                texture_resolution: 64,
                seed: 42,
                ..HairOptions::default()
            };
            let asset = build_character_hair(&opts, None)
                .unwrap_or_else(|e| panic!("AlphaCards {style:?} failed: {e}"));
            validate_topology(&asset.mesh)
                .unwrap_or_else(|e| panic!("AlphaCards {style:?} topology invalid: {e}"));

            assert_eq!(asset.style, style);
            assert_eq!(asset.geometry_mode, HairGeometryMode::AlphaCards);
            assert_eq!(asset.strand_count, 14);
            assert!(asset.triangle_count > 0);
            assert!(asset.is_alpha_masked);
            assert!(!asset.snapped_to_surface);
            assert_eq!(asset.material.alpha_mode, Some(export::AlphaMode::Mask));
            assert!(asset.material.double_sided);
            assert!((asset.material.alpha_cutoff - 0.45).abs() < 1e-6);
            assert!((asset.material.roughness - 0.58).abs() < 1e-6);
            assert_eq!(asset.material.metallic, 0.0);
            assert_eq!(asset.embedded_textures.len(), 1);

            let png_bytes = asset.embedded_textures.values().next().unwrap();
            let decoder = png::Decoder::new(std::io::Cursor::new(png_bytes));
            let mut reader = decoder.read_info().expect("valid RGBA PNG header");
            assert_eq!(reader.info().color_type, png::ColorType::Rgba);
            assert_eq!(reader.info().width, 64);
            assert_eq!(reader.info().height, 64);
            let mut buf = vec![0u8; reader.output_buffer_size().unwrap()];
            let info = reader.next_frame(&mut buf).expect("PNG frame decodes");
            let pixels = &buf[..info.buffer_size()];
            let mut has_alpha_0 = false;
            let mut has_alpha_255 = false;
            for px in pixels.as_chunks::<4>().0 {
                if px[3] == 0 {
                    has_alpha_0 = true;
                } else if px[3] == 255 {
                    has_alpha_255 = true;
                }
            }
            assert!(
                has_alpha_0,
                "{style:?} PNG must contain alpha == 0 cutout pixels"
            );
            assert!(
                has_alpha_255,
                "{style:?} PNG must contain alpha == 255 opaque strand pixels"
            );

            assert_eq!(
                asset.mesh.game_attributes.colors.len(),
                asset.mesh.faces.len()
            );
            let mut min_luma = f32::INFINITY;
            let mut max_luma = f32::NEG_INFINITY;
            for (fid, face) in &asset.mesh.faces {
                for uv in &face.corner_uvs {
                    assert!(
                        (0.0..=1.0).contains(&uv[0]) && (0.0..=1.0).contains(&uv[1]),
                        "{style:?} UV out of [0,1]: {uv:?}"
                    );
                }
                let cols = &asset.mesh.game_attributes.colors[fid];
                assert_eq!(cols.len(), face.vertices.len());
                for c in cols {
                    let luma = (c[0] + c[1] + c[2]) / 3.0;
                    min_luma = min_luma.min(luma);
                    max_luma = max_luma.max(luma);
                }
            }
            assert!(
                max_luma > min_luma + 0.3,
                "{style:?} COLOR_0 must exhibit root-occlusion -> tip-highlight gradient ({min_luma}..{max_luma})"
            );
        }

        let custom = build_character_hair(
            &HairOptions {
                geometry_mode: HairGeometryMode::AlphaCards,
                texture_resolution: 32,
                custom_guides: vec![
                    vec![[0.0, 0.0, 1.68], [0.0, -0.10, 1.66], [0.0, -0.18, 1.54]],
                    vec![[0.08, 0.0, 1.66], [0.10, -0.09, 1.62], [0.11, -0.16, 1.50]],
                ],
                ..HairOptions::default()
            },
            None,
        )
        .expect("custom guides build");
        validate_topology(&custom.mesh).expect("custom guides validate");
        assert_eq!(custom.strand_count, 2);
    }

    #[test]
    fn hair_stylized_clumps_snap_to_head_surface_and_pass_strict_validate() {
        let head_center = [0.0, 0.0, 1.55];
        let head_radius = 0.13;
        let head = make_head_sphere(head_center, head_radius);
        let head_index = TargetSurfaceIndex::from_mesh(&head).expect("head surface index");

        for style in [
            HairStyle::ShortCrop,
            HairStyle::SweptBack,
            HairStyle::Ponytail,
            HairStyle::Braid,
            HairStyle::Mohawk,
            HairStyle::Beard,
            HairStyle::Eyebrows,
            HairStyle::FurCollar,
            HairStyle::ShoulderPelt,
        ] {
            let opts = HairOptions {
                style,
                geometry_mode: HairGeometryMode::StylizedClumps,
                head_center,
                head_radius,
                strand_count: 15,
                segments_per_strand: 6,
                snap_offset: 0.005,
                seed: 7,
                ..HairOptions::default()
            };
            let asset = build_character_hair(&opts, Some(&head))
                .unwrap_or_else(|e| panic!("StylizedClumps {style:?} failed: {e}"));
            validate(&asset.mesh)
                .unwrap_or_else(|e| panic!("StylizedClumps {style:?} strict validate failed: {e}"));

            assert!(asset.snapped_to_surface);
            assert!(!asset.is_alpha_masked);
            assert_eq!(asset.material.alpha_mode, Some(export::AlphaMode::Opaque));
            assert!(!asset.material.double_sided);
            assert!(asset.embedded_textures.is_empty());
            assert_eq!(
                asset.mesh.game_attributes.colors.len(),
                asset.mesh.faces.len()
            );

            let incidence = counts(&asset.mesh).expect("clump edge incidence");
            assert!(
                incidence.values().all(|&c| c == 2),
                "{style:?} StylizedClumps must be watertight closed manifolds"
            );

            let min_surface_dist = asset
                .mesh
                .vertices
                .values()
                .map(|p| head_index.closest_point(p.map(f64::from)).2)
                .fold(f64::INFINITY, f64::min);
            assert!(
                min_surface_dist < 0.03,
                "{style:?} snapped clumps should sit near head surface (min_dist={min_surface_dist})"
            );
        }

        let hero = build_character_hair(
            &HairOptions {
                style: HairStyle::SweptBack,
                geometry_mode: HairGeometryMode::StylizedClumps,
                head_center,
                head_radius,
                strand_count: 12,
                ..HairOptions::default()
            },
            Some(&head),
        )
        .expect("hero clumps build");
        let mut export_opts = export::Options::default();
        export_opts.materials.insert(0, hero.material.clone());
        let glb = export::glb(&hero.mesh, &export_opts).expect("clumps GLB exports");
        crate::export_checks::check_glb_bytes(&glb).expect("clumps GLB check passes");
    }

    #[test]
    fn mirror_weld_half_box_removes_center_cap_and_forms_watertight_manifold() {
        let half_box = make_box_at([1.0, 1.0, 1.0], [0.5, 0.0, 0.0]);
        assert_eq!(half_box.faces.len(), 6);

        let report = mirror_weld_mesh(&half_box, &MirrorWeldOptions::default())
            .expect("half-box mirror weld succeeds");
        validate(&report.mesh).expect("mirrored box passes strict validate");

        assert_eq!(
            report.source_faces, 5,
            "coplanar x == 0 center cap must be removed"
        );
        assert_eq!(report.mirrored_faces, 5);
        assert_eq!(report.mesh.faces.len(), 10);
        assert_eq!(report.welded_center_vertices, 4);
        assert!(report.closed_manifold);

        let incidence = counts(&report.mesh).expect("mirrored box edge incidence");
        assert!(incidence.values().all(|&c| c == 2));

        let min_x = report
            .mesh
            .vertices
            .values()
            .map(|p| p[0])
            .fold(f32::INFINITY, f32::min);
        let max_x = report
            .mesh
            .vertices
            .values()
            .map(|p| p[0])
            .fold(f32::NEG_INFINITY, f32::max);
        assert!((min_x - (-1.0)).abs() < 1e-5, "min_x={min_x}");
        assert!((max_x - 1.0).abs() < 1e-5, "max_x={max_x}");

        let offset_report = mirror_weld_mesh(
            &half_box,
            &MirrorWeldOptions {
                offset_mirrored_uv: true,
                ..MirrorWeldOptions::default()
            },
        )
        .expect("offset UV mirror weld succeeds");
        validate(&offset_report.mesh).expect("offset UV mesh validates");
        let max_u = offset_report
            .mesh
            .faces
            .values()
            .flat_map(|f| f.corner_uvs.iter().map(|uv| uv[0]))
            .fold(f32::NEG_INFINITY, f32::max);
        assert!(
            max_u > 1.4,
            "mirrored UVs should be shifted by +0.5 U (max_u={max_u})"
        );

        let straddling = make_box_at([2.0, 1.0, 1.0], [0.2, 0.0, 0.0]);
        let clipped = mirror_weld_mesh(&straddling, &MirrorWeldOptions::default())
            .expect("straddling box clips and welds");
        validate(&clipped.mesh).expect("clipped symmetric box validates");
        assert!(clipped.closed_manifold);
        assert_eq!(clipped.welded_center_vertices, 4);

        let glb = export::glb(&report.mesh, &export::Options::default()).expect("GLB exports");
        crate::export_checks::check_glb_bytes(&glb).expect("mirrored box GLB check passes");
    }

    #[test]
    fn mirror_weld_separated_pauldron_creates_symmetric_watertight_pair() {
        let mut pauldron = make_box_at([0.3, 0.4, 0.3], [0.45, 0.0, 1.35]);
        for (&fid, face) in &pauldron.faces {
            pauldron
                .game_attributes
                .colors
                .insert(fid, vec![[0.8, 0.6, 0.2, 1.0]; face.vertices.len()]);
            pauldron
                .game_attributes
                .uv1
                .insert(fid, face.corner_uvs.clone());
        }

        let report = mirror_weld_mesh(&pauldron, &MirrorWeldOptions::default())
            .expect("separated pauldron mirrors cleanly");
        validate(&report.mesh).expect("mirrored pauldron pair passes strict validate");

        assert_eq!(report.source_faces, 6);
        assert_eq!(report.mirrored_faces, 6);
        assert_eq!(report.mesh.faces.len(), 12);
        assert_eq!(report.welded_center_vertices, 0);
        assert!(report.closed_manifold);
        assert_eq!(report.mesh.game_attributes.colors.len(), 12);
        assert_eq!(report.mesh.game_attributes.uv1.len(), 12);

        let min_x = report
            .mesh
            .vertices
            .values()
            .map(|p| p[0])
            .fold(f32::INFINITY, f32::min);
        let max_x = report
            .mesh
            .vertices
            .values()
            .map(|p| p[0])
            .fold(f32::NEG_INFINITY, f32::max);
        assert!((min_x - (-0.6)).abs() < 1e-5, "min_x={min_x}");
        assert!((max_x - 0.6).abs() < 1e-5, "max_x={max_x}");

        let left_pauldron = make_box_at([0.3, 0.4, 0.3], [-0.45, 0.0, 1.35]);
        let left_report = mirror_weld_mesh(&left_pauldron, &MirrorWeldOptions::default())
            .expect("-X separated pauldron mirrors cleanly");
        validate(&left_report.mesh).expect("-X mirrored pair validates");
        assert_eq!(left_report.mesh.faces.len(), 12);
        assert!(left_report.closed_manifold);
    }
}
