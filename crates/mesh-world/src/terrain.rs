//! Deterministic chunked heightfield terrain, Catmull-Rom spline road carving,
//! triplanar cliff-rock tagging, and 4-channel RGBA splatmap PNG compiler.
//!
//! Designed for MMO zones and Kiln/MoldPack streaming:
//! - Blends smooth FBM hills with Musgrave ridged multifractal cliffs (`ridge_weight`).
//! - Carves spline roads/rivers with a grade-clamped longitudinal profile and C1 Hermite
//!   bank falloff so road corridors remain guaranteed walkable for `NavMesh` baking.
//! - Splits the terrain grid into crack-free, edge-matched [`TerrainChunk`] meshes with
//!   triplanar cliff-rock tagging (material slot `1`) on faces steeper than `cliff_slope_deg`.
//! - Bakes a normalized 4-channel RGBA8 splatmap PNG (`R=grass`, `G=dirt`, `B=cliff_rock`,
//!   `A=road_cobble`) using a pure-Rust zero-dependency PNG encoder (`#![forbid(unsafe_code)]`,
//!   `wasm32-unknown-unknown` compatible).

use mesh_model::game::synth::MaterialPreset;
use mesh_model::{
    FaceShading, ModelError, PolyMesh, add_face, add_vertex, rebuild_edges_with_boundary,
};
use serde::{Deserialize, Serialize};

#[inline]
fn invalid(s: impl Into<String>) -> ModelError {
    ModelError::Invalid(s.into())
}

// ============================================================================
// Public Schema Types
// ============================================================================

/// Configuration for the deterministic chunked heightfield terrain generator.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct TerrainSpec {
    /// Deterministic PRNG seed controlling FBM hills and ridged multifractal cliffs.
    pub seed: u64,
    /// World XY dimensions `[width_x, depth_y]` centered around `origin[0..2]`.
    pub world_size: [f32; 2],
    /// World-space center origin `[x, y, z]`.
    pub origin: [f32; 3],
    /// Total heightfield grid cell counts `[nx, ny]` across `world_size` (`2..=256`).
    pub grid_resolution: [u32; 2],
    /// Vertical elevation range for FBM + ridged multifractal relief (`>= 0.0`).
    pub max_height: f32,
    /// Baseline ground elevation before relief and road carving.
    pub base_elevation: f32,
    /// Blend weight in `0.0..=1.0` between smooth FBM hills (`0.0`) and ridged cliffs (`1.0`).
    pub ridge_weight: f32,
    /// Streaming chunk partition `[chunks_x, chunks_y]` (`1..=16`).
    pub chunk_grid: [u32; 2],
    /// Slope threshold in degrees above which triangles receive triplanar cliff-rock tagging
    /// (material slot `1`) and dominant `B=cliff_rock` splatmap weights.
    pub cliff_slope_deg: f32,
    /// Square RGBA8 splatmap PNG resolution in pixels (`16..=1024`).
    pub splatmap_resolution: u32,
    /// Base terrain PBR synthesis preset when compiled inside `compile_zone`.
    pub material_preset: MaterialPreset,
}

impl Default for TerrainSpec {
    fn default() -> Self {
        Self {
            seed: 42,
            world_size: [64.0, 64.0],
            origin: [0.0, 0.0, 0.0],
            grid_resolution: [48, 48],
            max_height: 8.0,
            base_elevation: 0.0,
            ridge_weight: 0.45,
            chunk_grid: [2, 2],
            cliff_slope_deg: 36.0,
            splatmap_resolution: 128,
            material_preset: MaterialPreset::WeatheredStone,
        }
    }
}

/// Archetype for a carved terrain spline corridor.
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
pub enum RoadSplineKind {
    #[default]
    Road,
    River,
    Path,
}

/// Catmull-Rom spline road/river corridor carved smoothly into the terrain heightfield.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RoadSplineSpec {
    pub name: String,
    #[serde(default)]
    pub kind: RoadSplineKind,
    /// Ordered 2D world-space XY control points (`>= 2`).
    pub control_points: Vec<[f32; 2]>,
    /// Flat walkable corridor width in world units (`> 0.2`).
    #[serde(default = "default_spline_width")]
    pub width: f32,
    /// Smooth C1 Hermite bank transition width outside the flat corridor (`>= 0.1`).
    #[serde(default = "default_spline_bank_falloff")]
    pub bank_falloff: f32,
    /// Maximum allowed longitudinal grade in degrees (`1.0..=45.0`) enforced via
    /// iterative slope-clamping so carved roads remain guaranteed walkable for `NavMesh`.
    #[serde(default = "default_spline_max_grade_deg")]
    pub max_grade_deg: f32,
    /// Signed vertical inset applied to the carved corridor deck (e.g. `-0.12` for roadbed
    /// or `-0.8` for a recessed river channel).
    #[serde(default = "default_spline_cut_offset")]
    pub cut_offset: f32,
    /// Catmull-Rom curve subdivisions per control segment (`4..=64`).
    #[serde(default = "default_spline_samples_per_segment")]
    pub samples_per_segment: u32,
}

fn default_spline_width() -> f32 {
    3.2
}
fn default_spline_bank_falloff() -> f32 {
    2.5
}
fn default_spline_max_grade_deg() -> f32 {
    18.0
}
fn default_spline_cut_offset() -> f32 {
    -0.12
}
fn default_spline_samples_per_segment() -> u32 {
    16
}

/// One watertight, edge-matched streaming terrain chunk mesh.
#[derive(Clone, Debug)]
pub struct TerrainChunk {
    pub chunk_coord: [u32; 2],
    pub name: String,
    pub bounds_min: [f32; 3],
    pub bounds_max: [f32; 3],
    pub mesh: PolyMesh,
    pub cliff_face_count: usize,
    pub road_face_count: usize,
    pub triangle_count: usize,
}

/// Deterministic summary metrics for a compiled heightfield terrain + spline road network.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct TerrainMetrics {
    pub chunk_count: usize,
    pub total_vertices: usize,
    pub total_triangles: usize,
    pub min_elevation: f32,
    pub max_elevation: f32,
    pub cliff_face_count: usize,
    pub road_count: usize,
    pub road_face_count: usize,
    pub max_road_slope_deg: f32,
    pub splatmap_resolution: u32,
    pub splatmap_png_bytes: usize,
}

/// Complete compiled output from [`compile_terrain`].
#[derive(Clone, Debug)]
pub struct TerrainCompileOutput {
    pub chunks: Vec<TerrainChunk>,
    pub merged_mesh: PolyMesh,
    /// Raw `4 * res * res` RGBA8 splatmap (`R=grass, G=dirt, B=cliff_rock, A=road_cobble`).
    pub splatmap_rgba: Vec<u8>,
    /// Standard 8-bit RGBA PNG encoding of `splatmap_rgba`.
    pub splatmap_png: Vec<u8>,
    pub splatmap_resolution: u32,
    /// Sampled 3D centerlines `[x, y, z]` of every carved road spline after grade clamping.
    pub road_polylines: Vec<Vec<[f32; 3]>>,
    pub metrics: TerrainMetrics,
}

/// Precomputed deterministic heightfield + road-spline evaluator for point queries.
#[derive(Clone, Debug)]
pub struct CompiledTerrainField {
    spec: TerrainSpec,
    roads: Vec<SampledRoad>,
}

#[derive(Clone, Debug)]
struct SampledRoad {
    kind: RoadSplineKind,
    half_width: f64,
    bank_falloff: f64,
    cut_offset: f64,
    /// Sampled 3D centerline points `[x, y, target_z]` with grade-clamped elevation.
    points: Vec<[f64; 3]>,
}

// ============================================================================
// Deterministic Noise & Math Helpers
// ============================================================================

#[inline]
fn splitmix64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

#[inline]
fn quintic(t: f64) -> f64 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

#[inline]
fn smoothstep(e0: f64, e1: f64, x: f64) -> f64 {
    let d = e1 - e0;
    if d.abs() <= 1e-12 {
        return if x >= e1 { 1.0 } else { 0.0 };
    }
    let t = ((x - e0) / d).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn value_noise2(x: f64, y: f64, seed: u64) -> f64 {
    let hash2 = |ix: i32, iy: i32| -> f64 {
        let k = (ix as i64 as u64).wrapping_mul(0x9E37_79B1_85EB_CA87)
            ^ (iy as i64 as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F)
            ^ seed;
        ((splitmix64(k) >> 11) as f64) / ((1u64 << 53) as f64)
    };
    let ix = x.floor() as i32;
    let iy = y.floor() as i32;
    let fx = x - f64::from(ix);
    let fy = y - f64::from(iy);
    let ux = quintic(fx);
    let uy = quintic(fy);
    let n00 = hash2(ix, iy);
    let n10 = hash2(ix.wrapping_add(1), iy);
    let n01 = hash2(ix, iy.wrapping_add(1));
    let n11 = hash2(ix.wrapping_add(1), iy.wrapping_add(1));
    let a = n00 + (n10 - n00) * ux;
    let b = n01 + (n11 - n01) * ux;
    a + (b - a) * uy
}

/// 5-octave deterministic FBM in `[0.0, 1.0]`.
fn fbm_unit(x: f64, y: f64, seed: u64, base_freq: f64) -> f64 {
    let mut sum = 0.0;
    let mut amp = 0.5;
    let mut freq = base_freq;
    let mut norm = 0.0;
    for oct in 0..5u64 {
        let n = value_noise2(x * freq, y * freq, seed.wrapping_add(oct * 1013));
        sum += amp * n;
        norm += amp;
        amp *= 0.5;
        freq *= 2.03;
    }
    if norm > 0.0 {
        (sum / norm).clamp(0.0, 1.0)
    } else {
        0.5
    }
}

/// 4-octave Musgrave ridged multifractal noise in `[0.0, 1.0]` for sharp crags & cliffs.
fn ridged_unit(x: f64, y: f64, seed: u64, base_freq: f64) -> f64 {
    let mut sum = 0.0;
    let mut amp = 0.5;
    let mut freq = base_freq * 1.15;
    let mut weight = 1.0;
    let mut norm = 0.0;
    for oct in 0..4u64 {
        let signed = value_noise2(
            x * freq,
            y * freq,
            seed.wrapping_add(0x51F1_5EED + oct * 2027),
        ) * 2.0
            - 1.0;
        let mut ridge = 1.0 - signed.abs();
        ridge = (ridge * ridge) * weight;
        weight = (ridge * 1.6).clamp(0.2, 1.0);
        sum += ridge * amp;
        norm += amp;
        amp *= 0.5;
        freq *= 2.11;
    }
    if norm > 0.0 {
        (sum / norm).clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// Evaluate raw uncarved FBM + ridged multifractal elevation at world `(wx, wy)`.
fn eval_raw_elevation(spec: &TerrainSpec, wx: f64, wy: f64) -> f64 {
    let span = f64::from(spec.world_size[0].max(spec.world_size[1])).max(1.0);
    // Scale noise frequency cleanly relative to world extent so both small (24m) and large (256m)
    // zones exhibit realistic multi-hill and cliff relief.
    let base_freq = 2.6 / span;
    let fbm = fbm_unit(wx, wy, spec.seed, base_freq);
    let ridge = ridged_unit(wx, wy, spec.seed, base_freq);
    let rw = f64::from(spec.ridge_weight).clamp(0.0, 1.0);
    let relief = (1.0 - rw) * fbm + rw * ridge;
    f64::from(spec.origin[2]) + f64::from(spec.base_elevation) + f64::from(spec.max_height) * relief
}

// ============================================================================
// Catmull-Rom Spline Sampling & Grade-Clamped Corridor Profile
// ============================================================================

#[inline]
fn catmull_rom_2d(p0: [f64; 2], p1: [f64; 2], p2: [f64; 2], p3: [f64; 2], t: f64) -> [f64; 2] {
    let t2 = t * t;
    let t3 = t2 * t;
    let eval = |a: f64, b: f64, c: f64, d: f64| -> f64 {
        0.5 * ((2.0 * b)
            + (-a + c) * t
            + (2.0 * a - 5.0 * b + 4.0 * c - d) * t2
            + (-a + 3.0 * b - 3.0 * c + d) * t3)
    };
    [
        eval(p0[0], p1[0], p2[0], p3[0]),
        eval(p0[1], p1[1], p2[1], p3[1]),
    ]
}

fn sample_road_spline(
    spec: &TerrainSpec,
    road: &RoadSplineSpec,
) -> Result<SampledRoad, ModelError> {
    if road.control_points.len() < 2 {
        return Err(invalid(format!(
            "RoadSplineSpec '{}' requires at least 2 control points",
            road.name
        )));
    }
    if !road.width.is_finite() || road.width <= 0.2 {
        return Err(invalid(format!(
            "RoadSplineSpec '{}' width must be finite and > 0.2",
            road.name
        )));
    }
    if !road.bank_falloff.is_finite() || road.bank_falloff < 0.05 {
        return Err(invalid(format!(
            "RoadSplineSpec '{}' bank_falloff must be finite and >= 0.05",
            road.name
        )));
    }
    if !road.max_grade_deg.is_finite() || !(1.0..=45.0).contains(&road.max_grade_deg) {
        return Err(invalid(format!(
            "RoadSplineSpec '{}' max_grade_deg must be in 1.0..=45.0",
            road.name
        )));
    }
    if !road.cut_offset.is_finite() {
        return Err(invalid(format!(
            "RoadSplineSpec '{}' cut_offset must be finite",
            road.name
        )));
    }
    for &cp in &road.control_points {
        if !cp[0].is_finite() || !cp[1].is_finite() {
            return Err(invalid(format!(
                "RoadSplineSpec '{}' contains non-finite control point",
                road.name
            )));
        }
    }

    let cps: Vec<[f64; 2]> = road
        .control_points
        .iter()
        .map(|&p| [f64::from(p[0]), f64::from(p[1])])
        .collect();
    let n_cp = cps.len();
    let sub = road.samples_per_segment.clamp(4, 64) as usize;

    // Sample Catmull-Rom 2D centerline points.
    let mut xy_pts: Vec<[f64; 2]> = Vec::with_capacity((n_cp - 1) * sub + 1);
    for seg in 0..(n_cp - 1) {
        let p1 = cps[seg];
        let p2 = cps[seg + 1];
        let p0 = if seg == 0 {
            [2.0 * p1[0] - p2[0], 2.0 * p1[1] - p2[1]]
        } else {
            cps[seg - 1]
        };
        let p3 = if seg + 2 >= n_cp {
            [2.0 * p2[0] - p1[0], 2.0 * p2[1] - p1[1]]
        } else {
            cps[seg + 2]
        };
        let step_end = if seg + 2 == n_cp { sub + 1 } else { sub };
        for s in 0..step_end {
            let t = (s as f64) / (sub as f64);
            let p = catmull_rom_2d(p0, p1, p2, p3, t);
            if xy_pts.last().is_none_or(|prev| {
                let dx = p[0] - prev[0];
                let dy = p[1] - prev[1];
                dx * dx + dy * dy > 1e-10
            }) {
                xy_pts.push(p);
            }
        }
    }
    if xy_pts.len() < 2 {
        return Err(invalid(format!(
            "RoadSplineSpec '{}' collapsed to degenerate zero-length spline",
            road.name
        )));
    }

    // Evaluate raw terrain heights along the centerline.
    let m = xy_pts.len();
    let mut zs: Vec<f64> = xy_pts
        .iter()
        .map(|p| eval_raw_elevation(spec, p[0], p[1]))
        .collect();

    // Precompute segment arc lengths.
    let mut ds = Vec::with_capacity(m - 1);
    for i in 0..(m - 1) {
        let dx = xy_pts[i + 1][0] - xy_pts[i][0];
        let dy = xy_pts[i + 1][1] - xy_pts[i][1];
        ds.push((dx * dx + dy * dy).sqrt().max(1e-6));
    }

    // Gentle Laplacian smoothing (6 passes) to eliminate high-frequency noise bumps on the roadbed.
    let mut scratch = vec![0.0_f64; m];
    for _ in 0..6 {
        scratch[0] = zs[0];
        scratch[m - 1] = zs[m - 1];
        for i in 1..(m - 1) {
            scratch[i] = 0.25 * zs[i - 1] + 0.5 * zs[i] + 0.25 * zs[i + 1];
        }
        zs.copy_from_slice(&scratch);
    }

    // Iterative symmetric forward/backward slope-clamping pass: guarantees longitudinal slope
    // stays strictly <= max_grade_deg * 0.85 across steep terrain ridges.
    let max_tan = (f64::from(road.max_grade_deg) * 0.85).to_radians().tan();
    for _ in 0..96 {
        let mut changed = false;
        for i in 0..(m - 1) {
            let limit = ds[i] * max_tan;
            let diff = zs[i + 1] - zs[i];
            if diff.abs() > limit + 1e-9 {
                let mid = 0.5 * (zs[i] + zs[i + 1]);
                let half = 0.5 * limit * diff.signum();
                zs[i] = mid - half;
                zs[i + 1] = mid + half;
                changed = true;
            }
        }
        for i in (0..(m - 1)).rev() {
            let limit = ds[i] * max_tan;
            let diff = zs[i + 1] - zs[i];
            if diff.abs() > limit + 1e-9 {
                let mid = 0.5 * (zs[i] + zs[i + 1]);
                let half = 0.5 * limit * diff.signum();
                zs[i] = mid - half;
                zs[i + 1] = mid + half;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }

    let points: Vec<[f64; 3]> = xy_pts
        .into_iter()
        .zip(zs)
        .map(|(p, z)| [p[0], p[1], z])
        .collect();

    Ok(SampledRoad {
        kind: road.kind,
        half_width: 0.5 * f64::from(road.width),
        bank_falloff: f64::from(road.bank_falloff),
        cut_offset: f64::from(road.cut_offset),
        points,
    })
}

/// Closest point projection onto a sampled 3D road polyline in the XY plane.
/// Returns `(lateral_distance, interpolated_target_z)`.
fn closest_point_on_road(wx: f64, wy: f64, road: &SampledRoad) -> (f64, f64) {
    let mut best_d2 = f64::INFINITY;
    let mut best_z = 0.0_f64;
    for seg in road.points.windows(2) {
        let ax = seg[0][0];
        let ay = seg[0][1];
        let az = seg[0][2];
        let bx = seg[1][0];
        let by = seg[1][1];
        let bz = seg[1][2];
        let dx = bx - ax;
        let dy = by - ay;
        let len_sq = dx * dx + dy * dy;
        let t = if len_sq > 1e-12 {
            (((wx - ax) * dx + (wy - ay) * dy) / len_sq).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let cx = ax + dx * t;
        let cy = ay + dy * t;
        let d2 = (wx - cx) * (wx - cx) + (wy - cy) * (wy - cy);
        if d2 < best_d2 {
            best_d2 = d2;
            best_z = az + (bz - az) * t;
        }
    }
    (best_d2.sqrt(), best_z)
}

impl CompiledTerrainField {
    /// Construct a deterministic precomputed heightfield + grade-clamped spline road evaluator.
    pub fn build(spec: &TerrainSpec, roads: &[RoadSplineSpec]) -> Result<Self, ModelError> {
        validate_terrain_spec(spec)?;
        let mut sampled_roads = Vec::with_capacity(roads.len());
        for r in roads {
            sampled_roads.push(sample_road_spline(spec, r)?);
        }
        Ok(Self {
            spec: spec.clone(),
            roads: sampled_roads,
        })
    }

    /// Evaluate carved terrain `(elevation_z, road_cobble_weight, road_verge_weight)` at `(wx, wy)`.
    pub fn eval_height_and_road(&self, wx: f64, wy: f64) -> (f64, f64, f64) {
        let base_z = eval_raw_elevation(&self.spec, wx, wy);
        if self.roads.is_empty() {
            return (base_z, 0.0, 0.0);
        }

        let mut max_carve_w = 0.0_f64;
        let mut sum_w = 0.0_f64;
        let mut sum_wz = 0.0_f64;
        let mut cobble_w = 0.0_f64;
        let mut verge_w = 0.0_f64;

        for road in &self.roads {
            let (dist, target_z) = closest_point_on_road(wx, wy, road);
            let outer = road.half_width + road.bank_falloff;
            if dist < outer {
                // Smooth C1 Hermite falloff: 1.0 across flat roadbed [0..half_width],
                // smoothly decaying to 0.0 over [half_width..half_width + bank_falloff].
                let w = 1.0 - smoothstep(road.half_width, outer, dist);
                let deck_z = target_z + road.cut_offset;
                max_carve_w = max_carve_w.max(w);
                sum_w += w;
                sum_wz += w * deck_z;

                // Road cobble mask (A channel) tightly hugs the deck; dirt verge hugs the shoulder.
                let deck_edge = road.half_width * 0.92;
                let cobble_outer = road.half_width + (road.bank_falloff * 0.25).min(0.6);
                let cw = if road.kind == RoadSplineKind::River {
                    // Rivers paint dirt/bank sediment on banks and light channel weight.
                    (1.0 - smoothstep(deck_edge, cobble_outer, dist)) * 0.65
                } else {
                    1.0 - smoothstep(deck_edge, cobble_outer, dist)
                };
                cobble_w = cobble_w.max(cw);

                let shoulder_peak = 1.0 - smoothstep(road.half_width, outer, dist);
                verge_w = verge_w.max((shoulder_peak - cw).clamp(0.0, 1.0));
            }
        }

        if sum_w <= 1e-9 {
            return (base_z, 0.0, 0.0);
        }
        let blended_road_z = sum_wz / sum_w;
        let z = base_z + (blended_road_z - base_z) * max_carve_w;
        (z, cobble_w.clamp(0.0, 1.0), verge_w.clamp(0.0, 1.0))
    }

    /// Evaluate finite-difference terrain slope angle in degrees at `(wx, wy)`.
    pub fn eval_slope_deg(&self, wx: f64, wy: f64) -> f64 {
        let cell_x =
            f64::from(self.spec.world_size[0]) / f64::from(self.spec.grid_resolution[0].max(2));
        let cell_y =
            f64::from(self.spec.world_size[1]) / f64::from(self.spec.grid_resolution[1].max(2));
        let eps = (0.35 * cell_x.min(cell_y)).clamp(0.05, 0.5);
        let (zx1, _, _) = self.eval_height_and_road(wx + eps, wy);
        let (zx0, _, _) = self.eval_height_and_road(wx - eps, wy);
        let (zy1, _, _) = self.eval_height_and_road(wx, wy + eps);
        let (zy0, _, _) = self.eval_height_and_road(wx, wy - eps);
        let gx = (zx1 - zx0) / (2.0 * eps);
        let gy = (zy1 - zy0) / (2.0 * eps);
        (gx * gx + gy * gy).sqrt().atan().to_degrees()
    }

    /// Compute normalized 4-channel splat weights `[R=grass, G=dirt, B=cliff_rock, A=road_cobble]`
    /// summing to `1.0` at world `(wx, wy)`.
    pub fn eval_splat_weights(&self, wx: f64, wy: f64) -> [f32; 4] {
        let (z, cobble, verge) = self.eval_height_and_road(wx, wy);
        let slope_deg = self.eval_slope_deg(wx, wy);
        let cliff_thresh = f64::from(self.spec.cliff_slope_deg).clamp(10.0, 80.0);

        let road_a = cobble.clamp(0.0, 1.0);
        let remaining = (1.0 - road_a).max(0.0);

        // Steep faces become cliff_rock (B channel).
        let cliff_factor = smoothstep(cliff_thresh * 0.65, cliff_thresh * 1.1, slope_deg);
        let cliff_b = remaining * cliff_factor;

        // Medium slopes, road shoulders, and high altitudes blend into dirt (G channel).
        let base_z = f64::from(self.spec.origin[2]) + f64::from(self.spec.base_elevation);
        let norm_h = if self.spec.max_height > 1e-4 {
            ((z - base_z) / f64::from(self.spec.max_height)).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let breakup = value_noise2(wx * 0.23, wy * 0.23, self.spec.seed ^ 0xD1A7_BEEF);
        let dirt_raw = (verge * 0.85
            + smoothstep(cliff_thresh * 0.35, cliff_thresh * 0.8, slope_deg) * 0.55
            + smoothstep(0.68, 0.95, norm_h) * 0.35
            + breakup * 0.15)
            .clamp(0.0, 1.0);
        let non_cliff = (remaining - cliff_b).max(0.0);
        let dirt_g = non_cliff * dirt_raw;
        let grass_r = (non_cliff - dirt_g).max(0.0);

        let sum = grass_r + dirt_g + cliff_b + road_a;
        if sum > 1e-9 {
            [
                (grass_r / sum) as f32,
                (dirt_g / sum) as f32,
                (cliff_b / sum) as f32,
                (road_a / sum) as f32,
            ]
        } else {
            [1.0, 0.0, 0.0, 0.0]
        }
    }

    /// Evaluate carved terrain `(elevation_z, road_mask)` for zone compiler structure/scatter placement.
    pub fn sample_zone_ground(&self, wx: f64, wy: f64) -> (f64, f32) {
        let (z, cobble, verge) = self.eval_height_and_road(wx, wy);
        (z, cobble.max(verge) as f32)
    }

    /// Return the sampled 3D centerlines of every carved road spline.
    pub fn road_polylines_f32(&self) -> Vec<Vec<[f32; 3]>> {
        self.roads
            .iter()
            .map(|r| {
                r.points
                    .iter()
                    .map(|p| [p[0] as f32, p[1] as f32, (p[2] + r.cut_offset) as f32])
                    .collect()
            })
            .collect()
    }
}

// ============================================================================
// Pure-Rust Zero-Dependency RGBA8 PNG Encoder (RFC 1950 / ISO PNG)
// ============================================================================

fn crc32_ieee(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFF_u32;
    for &b in bytes {
        crc ^= u32::from(b);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

fn adler32(bytes: &[u8]) -> u32 {
    const MOD_ADLER: u32 = 65_521;
    let mut s1 = 1u32;
    let mut s2 = 0u32;
    for &b in bytes {
        s1 = (s1 + u32::from(b)) % MOD_ADLER;
        s2 = (s2 + s1) % MOD_ADLER;
    }
    (s2 << 16) | s1
}

fn write_png_chunk(out: &mut Vec<u8>, chunk_type: &[u8; 4], payload: &[u8]) {
    out.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    let crc_start = out.len();
    out.extend_from_slice(chunk_type);
    out.extend_from_slice(payload);
    let crc = crc32_ieee(&out[crc_start..]);
    out.extend_from_slice(&crc.to_be_bytes());
}

/// Encode `rgba` (`4 * width * height` bytes) into a standards-compliant 8-bit RGBA PNG
/// using uncompressed zlib stored blocks (`#![forbid(unsafe_code)]`, zero external deps).
pub fn encode_rgba8_png(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>, ModelError> {
    let expected = (width as usize)
        .checked_mul(height as usize)
        .and_then(|n| n.checked_mul(4))
        .ok_or_else(|| invalid("splatmap PNG dimensions overflow"))?;
    if width == 0 || height == 0 || rgba.len() != expected {
        return Err(invalid(format!(
            "encode_rgba8_png expected {expected} bytes for {width}x{height} RGBA, got {}",
            rgba.len()
        )));
    }

    let row_bytes = (width as usize) * 4;
    let mut raw_scanlines = Vec::with_capacity((row_bytes + 1) * (height as usize));
    for y in 0..(height as usize) {
        raw_scanlines.push(0u8); // Filter type 0 (None)
        let start = y * row_bytes;
        raw_scanlines.extend_from_slice(&rgba[start..(start + row_bytes)]);
    }

    // Wrap raw scanlines in RFC 1950 zlib stream with stored DEFLATE blocks (<= 65535 B each).
    let max_block = 65_535usize;
    let block_count = raw_scanlines.len().div_ceil(max_block).max(1);
    let mut zlib = Vec::with_capacity(2 + raw_scanlines.len() + block_count * 5 + 4);
    zlib.push(0x78); // CMF: DEFLATE, 32K window
    zlib.push(0x01); // FLG: no preset dict, FCHECK satisfies (0x7801 % 31 == 0)
    let mut offset = 0usize;
    while offset < raw_scanlines.len() {
        let end = (offset + max_block).min(raw_scanlines.len());
        let is_final = end == raw_scanlines.len();
        let len = (end - offset) as u16;
        let nlen = !len;
        zlib.push(u8::from(is_final));
        zlib.extend_from_slice(&len.to_le_bytes());
        zlib.extend_from_slice(&nlen.to_le_bytes());
        zlib.extend_from_slice(&raw_scanlines[offset..end]);
        offset = end;
    }
    zlib.extend_from_slice(&adler32(&raw_scanlines).to_be_bytes());

    let mut png = Vec::with_capacity(8 + 25 + zlib.len() + 24);
    png.extend_from_slice(&[137, 80, 78, 71, 13, 10, 26, 10]);

    let mut ihdr = [0u8; 13];
    ihdr[0..4].copy_from_slice(&width.to_be_bytes());
    ihdr[4..8].copy_from_slice(&height.to_be_bytes());
    ihdr[8] = 8; // Bit depth 8
    ihdr[9] = 6; // Color type 6 (RGBA)
    ihdr[10] = 0; // Compression 0
    ihdr[11] = 0; // Filter 0
    ihdr[12] = 0; // Interlace 0
    write_png_chunk(&mut png, b"IHDR", &ihdr);
    write_png_chunk(&mut png, b"IDAT", &zlib);
    write_png_chunk(&mut png, b"IEND", &[]);
    Ok(png)
}

/// Quantize normalized 4-channel float weights `[r, g, b, a]` into `u8` values summing to `255`.
fn quantize_splat_rgba(w: [f32; 4]) -> [u8; 4] {
    let mut out = [
        (w[0].clamp(0.0, 1.0) * 255.0).round() as i32,
        (w[1].clamp(0.0, 1.0) * 255.0).round() as i32,
        (w[2].clamp(0.0, 1.0) * 255.0).round() as i32,
        (w[3].clamp(0.0, 1.0) * 255.0).round() as i32,
    ];
    let sum: i32 = out.iter().sum();
    let delta = 255 - sum;
    if delta != 0 {
        let mut best_idx = 0usize;
        for i in 1..4 {
            if out[i] > out[best_idx] {
                best_idx = i;
            }
        }
        out[best_idx] = (out[best_idx] + delta).clamp(0, 255);
    }
    [out[0] as u8, out[1] as u8, out[2] as u8, out[3] as u8]
}

// ============================================================================
// Chunked Heightfield & Splatmap Compilation
// ============================================================================

fn validate_terrain_spec(spec: &TerrainSpec) -> Result<(), ModelError> {
    if !spec.world_size[0].is_finite()
        || !spec.world_size[1].is_finite()
        || spec.world_size[0] <= 1.0
        || spec.world_size[1] <= 1.0
    {
        return Err(invalid(
            "TerrainSpec::world_size components must be finite and > 1.0",
        ));
    }
    if spec.origin.iter().any(|c| !c.is_finite()) {
        return Err(invalid("TerrainSpec::origin must be finite"));
    }
    if !(2..=256).contains(&spec.grid_resolution[0])
        || !(2..=256).contains(&spec.grid_resolution[1])
    {
        return Err(invalid(
            "TerrainSpec::grid_resolution components must be in 2..=256",
        ));
    }
    if !spec.max_height.is_finite() || spec.max_height < 0.0 {
        return Err(invalid("TerrainSpec::max_height must be finite and >= 0.0"));
    }
    if !spec.base_elevation.is_finite() {
        return Err(invalid("TerrainSpec::base_elevation must be finite"));
    }
    if !spec.ridge_weight.is_finite() || !(0.0..=1.0).contains(&spec.ridge_weight) {
        return Err(invalid("TerrainSpec::ridge_weight must be in 0.0..=1.0"));
    }
    if !(1..=16).contains(&spec.chunk_grid[0]) || !(1..=16).contains(&spec.chunk_grid[1]) {
        return Err(invalid(
            "TerrainSpec::chunk_grid components must be in 1..=16",
        ));
    }
    if !spec.cliff_slope_deg.is_finite() || !(5.0..=85.0).contains(&spec.cliff_slope_deg) {
        return Err(invalid(
            "TerrainSpec::cliff_slope_deg must be in 5.0..=85.0",
        ));
    }
    if !(16..=1024).contains(&spec.splatmap_resolution) {
        return Err(invalid(
            "TerrainSpec::splatmap_resolution must be in 16..=1024",
        ));
    }
    Ok(())
}

/// Compute exact geometric slope angle (degrees from vertical +Z) of triangle `(p0, p1, p2)`.
fn triangle_slope_deg(p0: [f32; 3], p1: [f32; 3], p2: [f32; 3]) -> f32 {
    let e1 = [
        f64::from(p1[0]) - f64::from(p0[0]),
        f64::from(p1[1]) - f64::from(p0[1]),
        f64::from(p1[2]) - f64::from(p0[2]),
    ];
    let e2 = [
        f64::from(p2[0]) - f64::from(p0[0]),
        f64::from(p2[1]) - f64::from(p0[1]),
        f64::from(p2[2]) - f64::from(p0[2]),
    ];
    let nx = e1[1] * e2[2] - e1[2] * e2[1];
    let ny = e1[2] * e2[0] - e1[0] * e2[2];
    let nz = e1[0] * e2[1] - e1[1] * e2[0];
    let len = (nx * nx + ny * ny + nz * nz).sqrt();
    if len <= 1e-12 {
        return 0.0;
    }
    let cos_z = (nz.abs() / len).clamp(0.0, 1.0);
    cos_z.acos().to_degrees() as f32
}

struct GridBuildResult {
    mesh: PolyMesh,
    bounds_min: [f32; 3],
    bounds_max: [f32; 3],
    cliff_face_count: usize,
    road_face_count: usize,
    max_road_slope_deg: f32,
}

#[allow(clippy::too_many_arguments)]
fn build_grid_submesh(
    positions: &[[f32; 3]],
    splat_colors: &[[f32; 4]],
    road_weights: &[f32],
    full_nx: usize,
    full_ny: usize,
    x_start: usize,
    x_end: usize,
    y_start: usize,
    y_end: usize,
    cliff_slope_deg: f32,
) -> Result<GridBuildResult, ModelError> {
    let full_stride = full_nx + 1;
    let sub_nx = x_end - x_start;
    let sub_ny = y_end - y_start;
    let sub_stride = sub_nx + 1;

    let mut mesh = PolyMesh::default();
    let mut vids = Vec::with_capacity((sub_nx + 1) * (sub_ny + 1));
    let mut bounds_min = [f32::INFINITY; 3];
    let mut bounds_max = [f32::NEG_INFINITY; 3];

    for gy in y_start..=y_end {
        for gx in x_start..=x_end {
            let p = positions[gy * full_stride + gx];
            for axis in 0..3 {
                bounds_min[axis] = bounds_min[axis].min(p[axis]);
                bounds_max[axis] = bounds_max[axis].max(p[axis]);
            }
            vids.push(add_vertex(&mut mesh, p)?);
        }
    }

    let inv_nx = 1.0 / (full_nx as f32);
    let inv_ny = 1.0 / (full_ny as f32);
    let mut cliff_face_count = 0usize;
    let mut road_face_count = 0usize;
    let mut max_road_slope_deg = 0.0_f32;

    for ly in 0..sub_ny {
        let gy = y_start + ly;
        for lx in 0..sub_nx {
            let gx = x_start + lx;
            let la = ly * sub_stride + lx;
            let lb = la + 1;
            let lc = la + sub_stride + 1;
            let ld = la + sub_stride;

            let ga = gy * full_stride + gx;
            let gb = ga + 1;
            let gc = ga + full_stride + 1;
            let gd = ga + full_stride;

            let uv_of = |g_idx: usize| -> [f32; 2] {
                [
                    (g_idx % full_stride) as f32 * inv_nx,
                    (g_idx / full_stride) as f32 * inv_ny,
                ]
            };

            for (loc, glob) in [([la, lb, lc], [ga, gb, gc]), ([la, lc, ld], [ga, gc, gd])] {
                let slope =
                    triangle_slope_deg(positions[glob[0]], positions[glob[1]], positions[glob[2]]);
                let road_min = road_weights[glob[0]]
                    .min(road_weights[glob[1]])
                    .min(road_weights[glob[2]]);
                let is_road_deck = road_min >= 0.85;
                if is_road_deck {
                    road_face_count += 1;
                    max_road_slope_deg = max_road_slope_deg.max(slope);
                }

                // Tag steep non-road faces with material slot 1 (triplanar cliff-rock).
                let is_cliff = !is_road_deck && slope >= cliff_slope_deg;
                let mat_slot = if is_cliff {
                    cliff_face_count += 1;
                    1u32
                } else {
                    0u32
                };

                let fid = add_face(
                    &mut mesh,
                    loc.map(|i| vids[i]).to_vec(),
                    glob.map(uv_of).to_vec(),
                    mat_slot,
                )?;
                if let Some(f) = mesh.faces.get_mut(&fid) {
                    f.shading = FaceShading::Smooth;
                }
                mesh.game_attributes
                    .colors
                    .insert(fid, glob.map(|i| splat_colors[i]).to_vec());
            }
        }
    }

    rebuild_edges_with_boundary(&mut mesh)?;
    Ok(GridBuildResult {
        mesh,
        bounds_min,
        bounds_max,
        cliff_face_count,
        road_face_count,
        max_road_slope_deg,
    })
}

/// Compile a deterministic chunked heightfield terrain, carve spline roads with grade-clamped
/// walkable corridors and smooth Hermite banks, tag triplanar cliff-rock faces, and bake a
/// normalized 4-channel RGBA splatmap PNG (`R=grass`, `G=dirt`, `B=cliff_rock`, `A=road_cobble`).
pub fn compile_terrain(
    spec: &TerrainSpec,
    roads: &[RoadSplineSpec],
) -> Result<TerrainCompileOutput, ModelError> {
    let field = CompiledTerrainField::build(spec, roads)?;
    let nx = spec.grid_resolution[0] as usize;
    let ny = spec.grid_resolution[1] as usize;
    let stride = nx + 1;

    let x0 = f64::from(spec.origin[0]) - 0.5 * f64::from(spec.world_size[0]);
    let y0 = f64::from(spec.origin[1]) - 0.5 * f64::from(spec.world_size[1]);
    let dx = f64::from(spec.world_size[0]) / (nx as f64);
    let dy = f64::from(spec.world_size[1]) / (ny as f64);

    // 1. Sample full heightfield vertex grid once so all chunks share bit-exact boundary heights.
    let grid_count = (nx + 1) * (ny + 1);
    let mut positions = Vec::with_capacity(grid_count);
    let mut splat_colors = Vec::with_capacity(grid_count);
    let mut road_weights = Vec::with_capacity(grid_count);
    let mut min_elev = f32::INFINITY;
    let mut max_elev = f32::NEG_INFINITY;

    for iy in 0..=ny {
        let wy = y0 + (iy as f64) * dy;
        for ix in 0..=nx {
            let wx = x0 + (ix as f64) * dx;
            let (wz, cobble, _) = field.eval_height_and_road(wx, wy);
            let splat = field.eval_splat_weights(wx, wy);
            let z_f32 = wz as f32;
            min_elev = min_elev.min(z_f32);
            max_elev = max_elev.max(z_f32);
            positions.push([wx as f32, wy as f32, z_f32]);
            splat_colors.push(splat);
            road_weights.push(cobble as f32);
        }
    }
    let _ = stride;

    // 2. Build seamless merged heightfield mesh (for TrimeshBvh & NavMesh baking).
    let merged = build_grid_submesh(
        &positions,
        &splat_colors,
        &road_weights,
        nx,
        ny,
        0,
        nx,
        0,
        ny,
        spec.cliff_slope_deg,
    )?;

    // 3. Partition into crack-free streaming chunks sharing exact boundary vertex positions.
    let cx_count = (spec.chunk_grid[0] as usize).min(nx).max(1);
    let cy_count = (spec.chunk_grid[1] as usize).min(ny).max(1);
    let mut chunks = Vec::with_capacity(cx_count * cy_count);

    for cy in 0..cy_count {
        let y_start = (cy * ny) / cy_count;
        let y_end = ((cy + 1) * ny) / cy_count;
        if y_end <= y_start {
            continue;
        }
        for cx in 0..cx_count {
            let x_start = (cx * nx) / cx_count;
            let x_end = ((cx + 1) * nx) / cx_count;
            if x_end <= x_start {
                continue;
            }
            let sub = build_grid_submesh(
                &positions,
                &splat_colors,
                &road_weights,
                nx,
                ny,
                x_start,
                x_end,
                y_start,
                y_end,
                spec.cliff_slope_deg,
            )?;
            let tri_count = sub.mesh.faces.len();
            chunks.push(TerrainChunk {
                chunk_coord: [cx as u32, cy as u32],
                name: format!("terrain_chunk_{cx}_{cy}"),
                bounds_min: sub.bounds_min,
                bounds_max: sub.bounds_max,
                mesh: sub.mesh,
                cliff_face_count: sub.cliff_face_count,
                road_face_count: sub.road_face_count,
                triangle_count: tri_count,
            });
        }
    }

    // 4. Bake 4-channel RGBA splatmap (`R=grass, G=dirt, B=cliff_rock, A=road_cobble`) in UV0 space.
    let res = spec.splatmap_resolution;
    let res_usize = res as usize;
    let mut splatmap_rgba = Vec::with_capacity(res_usize * res_usize * 4);
    for py in 0..res_usize {
        let v = (py as f64 + 0.5) / (res_usize as f64);
        let wy = y0 + v * f64::from(spec.world_size[1]);
        for px in 0..res_usize {
            let u = (px as f64 + 0.5) / (res_usize as f64);
            let wx = x0 + u * f64::from(spec.world_size[0]);
            let weights = field.eval_splat_weights(wx, wy);
            splatmap_rgba.extend_from_slice(&quantize_splat_rgba(weights));
        }
    }
    let splatmap_png = encode_rgba8_png(res, res, &splatmap_rgba)?;

    // Measure longitudinal slope directly along road centerlines as well as roadbed triangles.
    let road_polylines = field.road_polylines_f32();
    let mut max_road_slope_deg = merged.max_road_slope_deg;
    for poly in &road_polylines {
        for seg in poly.windows(2) {
            let dx = f64::from(seg[1][0]) - f64::from(seg[0][0]);
            let dy = f64::from(seg[1][1]) - f64::from(seg[0][1]);
            let dz = (f64::from(seg[1][2]) - f64::from(seg[0][2])).abs();
            let horiz = (dx * dx + dy * dy).sqrt();
            if horiz > 1e-6 {
                let deg = (dz / horiz).atan().to_degrees() as f32;
                max_road_slope_deg = max_road_slope_deg.max(deg);
            }
        }
    }

    let metrics = TerrainMetrics {
        chunk_count: chunks.len(),
        total_vertices: merged.mesh.vertices.len(),
        total_triangles: merged.mesh.faces.len(),
        min_elevation: min_elev,
        max_elevation: max_elev,
        cliff_face_count: merged.cliff_face_count,
        road_count: roads.len(),
        road_face_count: merged.road_face_count,
        max_road_slope_deg,
        splatmap_resolution: res,
        splatmap_png_bytes: splatmap_png.len(),
    };

    Ok(TerrainCompileOutput {
        chunks,
        merged_mesh: merged.mesh,
        splatmap_rgba,
        splatmap_png,
        splatmap_resolution: res,
        road_polylines,
        metrics,
    })
}
