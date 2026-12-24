//! Procedural vegetation generator with tapered branches, oriented alpha-cutout leaf cards,
//! procedural albedo + tangent-space normal leaf atlases, baked `COLOR_0` wind-weight vertex
//! colors, automatic LOD1 reduction, and cross-card billboard impostors.
//!
//! All algorithms are `#![forbid(unsafe_code)]`, `wasm32-unknown-unknown`-compatible,
//! and strictly deterministic (`BTreeMap`/`BTreeSet` iteration only, SplitMix64 PRNG).

use super::export::{AlphaMode, EmbeddedTextures, Material, TextureReference};
use super::*;
use std::f64::consts::{PI, TAU};

const MIN_TEX_RES: u32 = 64;
const MAX_TEX_RES: u32 = 512;

/// Botanical species archetype supported by [`generate_foliage`].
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
#[serde(rename_all = "snake_case")]
pub enum FoliageSpecies {
    PineTree,
    GnarledOak,
    Deadwood,
    Shrub,
    GrassClump,
}

impl FoliageSpecies {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::PineTree => "pine_tree",
            Self::GnarledOak => "gnarled_oak",
            Self::Deadwood => "deadwood",
            Self::Shrub => "shrub",
            Self::GrassClump => "grass_clump",
        }
    }
}

/// Parameters controlling [`generate_foliage`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct FoliageParams {
    pub species: FoliageSpecies,
    pub seed: u64,
    /// Target vertical height in meters (`0.15..=40.0`).
    pub height: f32,
    /// Characteristic canopy / clump radius in meters (`0.08..=20.0`).
    pub canopy_radius: f32,
    /// Recursive branching depth (`0..=4`).
    pub branch_depth: u32,
    /// Leaf card density factor in `0.0..=1.0` (`Deadwood` emits bare wood when `0.0`).
    pub leaf_density: f32,
    /// Square pixel resolution for procedural leaf and impostor PNG atlases (`64..=512`, default `128`).
    pub texture_resolution: u32,
}

impl Default for FoliageParams {
    fn default() -> Self {
        Self::for_species(FoliageSpecies::GnarledOak, 1)
    }
}

impl FoliageParams {
    /// Construct botanically proportioned default parameters for `species`.
    pub fn for_species(species: FoliageSpecies, seed: u64) -> Self {
        match species {
            FoliageSpecies::PineTree => Self {
                species,
                seed,
                height: 7.2,
                canopy_radius: 2.3,
                branch_depth: 2,
                leaf_density: 0.85,
                texture_resolution: 128,
            },
            FoliageSpecies::GnarledOak => Self {
                species,
                seed,
                height: 6.0,
                canopy_radius: 3.1,
                branch_depth: 3,
                leaf_density: 0.85,
                texture_resolution: 128,
            },
            FoliageSpecies::Deadwood => Self {
                species,
                seed,
                height: 5.0,
                canopy_radius: 2.0,
                branch_depth: 3,
                leaf_density: 0.0,
                texture_resolution: 128,
            },
            FoliageSpecies::Shrub => Self {
                species,
                seed,
                height: 1.35,
                canopy_radius: 1.15,
                branch_depth: 2,
                leaf_density: 0.90,
                texture_resolution: 128,
            },
            FoliageSpecies::GrassClump => Self {
                species,
                seed,
                height: 0.65,
                canopy_radius: 0.55,
                branch_depth: 0,
                leaf_density: 0.90,
                texture_resolution: 128,
            },
        }
    }
}

/// Procedural alpha-cutout leaf card atlas (RGBA8 albedo + RGB8 tangent-space normal PNG).
#[derive(Clone, Debug, PartialEq)]
pub struct FoliageAtlas {
    pub resolution: u32,
    pub albedo_png: Vec<u8>,
    pub normal_png: Vec<u8>,
    /// Fraction of atlas pixels with `alpha >= 128` in `[0.0, 1.0]`.
    pub alpha_coverage: f32,
}

/// Deterministic geometry & wind-weight telemetry returned in [`FoliageAsset`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct FoliageStats {
    pub species: FoliageSpecies,
    pub lod0_vertices: usize,
    pub lod0_faces: usize,
    pub lod1_vertices: usize,
    pub lod1_faces: usize,
    pub impostor_vertices: usize,
    pub impostor_faces: usize,
    pub branch_segments: usize,
    pub leaf_cards: usize,
    pub actual_height: f32,
    pub actual_radius: f32,
    pub root_wind_min: f32,
    pub crown_wind_max: f32,
    pub atlas_alpha_coverage: f32,
}

/// Complete game-ready vegetation asset produced by [`generate_foliage`].
///
/// Material slot conventions:
/// - `0`: Bark / woody stem material
/// - `1`: Alpha-cutout foliage cards (`AlphaMode::Mask`, `double_sided: true`, `leaf_albedo.png` + `leaf_normal.png`)
/// - `2`: Cross-card billboard impostor (`AlphaMode::Mask`, `double_sided: true`, `impostor_albedo.png`)
///
/// Vertex color (`COLOR_0` / `game_attributes.colors`) wind-weight encoding:
/// - `R`: `trunk_sway` (`0.0` pinned at root → `~1.0` at crown apex)
/// - `G`: `branch_flutter` (radial & branch-order secondary sway weight)
/// - `B`: `leaf_phase` (deterministic per-branch/cluster phase offset in `0.0..=1.0`)
/// - `A`: `canopy_ao` (self-shadowing ambient occlusion in `0.25..=1.0`)
#[derive(Clone, Debug)]
pub struct FoliageAsset {
    pub species: FoliageSpecies,
    pub mesh: PolyMesh,
    pub lod1_mesh: PolyMesh,
    pub impostor_mesh: PolyMesh,
    pub materials: BTreeMap<u32, Material>,
    pub embedded_textures: EmbeddedTextures,
    pub atlas: FoliageAtlas,
    pub impostor_albedo_png: Vec<u8>,
    pub stats: FoliageStats,
}

// ============================================================================
// Deterministic RNG & Vector Math Helpers
// ============================================================================

#[inline]
fn splitmix64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

struct Rng {
    state: u64,
}

impl Rng {
    fn new(seed: u64) -> Self {
        Self {
            state: splitmix64(seed ^ 0xF011_A6E0_1337_CAFE),
        }
    }

    fn next_u64(&mut self) -> u64 {
        self.state = splitmix64(self.state);
        self.state
    }

    fn next_f64(&mut self) -> f64 {
        ((self.next_u64() >> 11) as f64) / ((1u64 << 53) as f64)
    }

    fn range(&mut self, lo: f64, hi: f64) -> f64 {
        lo + self.next_f64() * (hi - lo)
    }
}

#[inline]
fn v_add(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

#[inline]
fn v_sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

#[inline]
fn v_scale(a: [f64; 3], s: f64) -> [f64; 3] {
    [a[0] * s, a[1] * s, a[2] * s]
}

#[inline]
fn v_dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[inline]
fn v_cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

#[inline]
fn v_len(a: [f64; 3]) -> f64 {
    v_dot(a, a).sqrt()
}

#[inline]
fn v_norm(a: [f64; 3]) -> [f64; 3] {
    let l = v_len(a);
    if l > 1e-12 {
        [a[0] / l, a[1] / l, a[2] / l]
    } else {
        [0.0, 0.0, 1.0]
    }
}

fn orthonormal_frame(tangent: [f64; 3]) -> ([f64; 3], [f64; 3]) {
    let t = v_norm(tangent);
    let up = if t[2].abs() < 0.92 {
        [0.0, 0.0, 1.0]
    } else {
        [1.0, 0.0, 0.0]
    };
    let u = v_norm(v_cross(up, t));
    let v = v_norm(v_cross(t, u));
    (u, v)
}

#[inline]
fn to_f32_3(p: [f64; 3]) -> [f32; 3] {
    [p[0] as f32, p[1] as f32, p[2] as f32]
}

// ============================================================================
// Branch Skeleton & Leaf Card Data Structures
// ============================================================================

#[derive(Clone, Debug)]
struct BranchNode {
    pos: [f64; 3],
    radius: f64,
    v_coord: f64,
}

#[derive(Clone, Debug)]
struct BranchTube {
    nodes: Vec<BranchNode>,
    order: u32,
    phase: f32,
}

#[derive(Clone, Debug)]
struct LeafCardPlacement {
    origin: [f64; 3],
    dir: [f64; 3],
    side: [f64; 3],
    width: f64,
    length: f64,
    arch: f64,
    tip_taper: f64,
    order: u32,
    phase: f32,
}

fn validate_params(params: &FoliageParams) -> Result<(), ModelError> {
    if !params.height.is_finite() || !(0.15..=40.0).contains(&params.height) {
        return Err(invalid("foliage height must be finite in 0.15..=40.0 m"));
    }
    if !params.canopy_radius.is_finite() || !(0.08..=20.0).contains(&params.canopy_radius) {
        return Err(invalid(
            "foliage canopy_radius must be finite in 0.08..=20.0 m",
        ));
    }
    if params.branch_depth > 4 {
        return Err(invalid("foliage branch_depth must be in 0..=4"));
    }
    if !params.leaf_density.is_finite() || !(0.0..=1.0).contains(&params.leaf_density) {
        return Err(invalid("foliage leaf_density must be finite in 0.0..=1.0"));
    }
    if !(MIN_TEX_RES..=MAX_TEX_RES).contains(&params.texture_resolution) {
        return Err(invalid(format!(
            "foliage texture_resolution must be in {MIN_TEX_RES}..={MAX_TEX_RES}"
        )));
    }
    Ok(())
}

// ============================================================================
// Wind-Weight Vertex Color Baking (R=trunk_sway, G=branch_flutter, B=phase, A=AO)
// ============================================================================

fn compute_wind_color(
    pos: [f64; 3],
    height: f64,
    canopy_radius: f64,
    order: u32,
    is_leaf: bool,
    leaf_tip_factor: f64,
    phase: f32,
) -> [f32; 4] {
    let h_norm = (pos[2] / height.max(1e-4)).clamp(0.0, 1.0);
    // Pin root strictly at 0.0 for ground attachment stability.
    let trunk_sway = if h_norm <= 0.025 {
        0.0
    } else {
        ((h_norm - 0.025) / 0.975).clamp(0.0, 1.0).powf(1.25)
    };

    let radial = (pos[0] * pos[0] + pos[1] * pos[1]).sqrt();
    let r_norm = (radial / canopy_radius.max(1e-4)).clamp(0.0, 1.0);
    let order_weight = ((order as f64) * 0.25).min(0.75);
    let branch_flutter = if is_leaf {
        (0.25 + 0.45 * leaf_tip_factor + 0.30 * r_norm).clamp(0.0, 1.0)
    } else if h_norm <= 0.025 {
        0.0
    } else {
        (order_weight * (0.35 + 0.65 * r_norm)).clamp(0.0, 1.0)
    };

    // Canopy self-shadowing AO: darker near crown interior & root base, brighter on upper outer tips.
    let canopy_center_z = height * 0.62;
    let dz = (pos[2] - canopy_center_z) / (height * 0.45).max(1e-4);
    let outer_shell = (r_norm * 0.65 + h_norm * 0.55 + dz.max(0.0) * 0.25).clamp(0.0, 1.0);
    let canopy_ao = if is_leaf {
        (0.32 + 0.68 * outer_shell).clamp(0.25, 1.0)
    } else {
        (0.28 + 0.55 * h_norm + 0.17 * r_norm).clamp(0.25, 1.0)
    };

    [
        trunk_sway as f32,
        branch_flutter as f32,
        phase.clamp(0.0, 1.0),
        canopy_ao as f32,
    ]
}

// ============================================================================
// Procedural Skeleton & Card Builders Per Species
// ============================================================================

fn build_pine_skeleton(
    params: &FoliageParams,
    rng: &mut Rng,
) -> (Vec<BranchTube>, Vec<LeafCardPlacement>) {
    let h = f64::from(params.height);
    let r_canopy = f64::from(params.canopy_radius);
    let mut tubes = Vec::new();
    let mut cards = Vec::new();

    // Slightly swaying tapered conifer trunk with flared root collar.
    let trunk_steps = 8usize;
    let lean_x = rng.range(-0.04, 0.04) * h;
    let lean_y = rng.range(-0.04, 0.04) * h;
    let base_r = (h * 0.042).clamp(0.06, r_canopy * 0.22);
    let mut trunk_nodes = Vec::with_capacity(trunk_steps + 1);
    let mut v_acc = 0.0;
    let mut prev = [0.0, 0.0, 0.0];
    for i in 0..=trunk_steps {
        let t = (i as f64) / (trunk_steps as f64);
        let z = t * h;
        let x = lean_x * t * t;
        let y = lean_y * t * t;
        let pos = [x, y, z];
        if i > 0 {
            v_acc += v_len(v_sub(pos, prev)) / (base_r * TAU).max(0.25);
        }
        prev = pos;
        let flare = if i == 0 { 1.38 } else { 1.0 };
        let radius = (base_r * (1.0 - 0.90 * t) * flare).max(0.010);
        trunk_nodes.push(BranchNode {
            pos,
            radius,
            v_coord: v_acc,
        });
    }
    tubes.push(BranchTube {
        nodes: trunk_nodes.clone(),
        order: 0,
        phase: rng.next_f64() as f32,
    });

    // Tiered whorls of drooping lateral conifer boughs from 22% to 92% height.
    let whorl_count = (4 + params.branch_depth as usize * 2).clamp(4, 10);
    for w in 0..whorl_count {
        let wt = 0.22 + 0.70 * (w as f64) / ((whorl_count - 1).max(1) as f64);
        let z0 = wt * h;
        let cx = lean_x * wt * wt;
        let cy = lean_y * wt * wt;
        let tier_r = r_canopy * (1.0 - 0.82 * ((wt - 0.22) / 0.70)).max(0.18);
        let boughs = if wt > 0.78 { 4 } else { 5 };
        let base_ang = (w as f64) * 0.65 + rng.range(0.0, 0.4);

        for b in 0..boughs {
            let ang = base_ang + TAU * (b as f64) / (boughs as f64) + rng.range(-0.18, 0.18);
            let dir_xy = [ang.cos(), ang.sin(), 0.0];
            let b_len = tier_r * rng.range(0.82, 1.10);
            let b_r0 = (base_r * (1.0 - 0.65 * wt) * 0.40).max(0.018);
            let phase = rng.next_f64() as f32;

            let p0 = [cx, cy, z0];
            let p1 = [
                cx + dir_xy[0] * b_len * 0.52,
                cy + dir_xy[1] * b_len * 0.52,
                z0 - b_len * 0.12,
            ];
            let p2 = [
                cx + dir_xy[0] * b_len,
                cy + dir_xy[1] * b_len,
                z0 - b_len * 0.06 + 0.08 * h * 0.04,
            ];
            let d1 = v_len(v_sub(p1, p0));
            let d2 = v_len(v_sub(p2, p1));
            tubes.push(BranchTube {
                nodes: vec![
                    BranchNode {
                        pos: p0,
                        radius: b_r0,
                        v_coord: 0.0,
                    },
                    BranchNode {
                        pos: p1,
                        radius: (b_r0 * 0.62).max(0.012),
                        v_coord: d1 * 2.0,
                    },
                    BranchNode {
                        pos: p2,
                        radius: (b_r0 * 0.28).max(0.008),
                        v_coord: (d1 + d2) * 2.0,
                    },
                ],
                order: 1,
                phase,
            });

            if params.leaf_density > 0.01 {
                let cards_per_bough =
                    ((2.0 + 3.0 * f64::from(params.leaf_density)).round() as usize).clamp(1, 5);
                let side = [-ang.sin(), ang.cos(), 0.0];
                for c in 0..cards_per_bough {
                    let ct = 0.28 + 0.72 * (c as f64) / ((cards_per_bough - 1).max(1) as f64);
                    let pos = if ct < 0.5 {
                        v_add(p0, v_scale(v_sub(p1, p0), ct * 2.0))
                    } else {
                        v_add(p1, v_scale(v_sub(p2, p1), (ct - 0.5) * 2.0))
                    };
                    let card_w = (b_len * 0.50).clamp(0.16, 1.35);
                    let card_l = (b_len * 0.56).clamp(0.22, 1.45);
                    let s_sign = if c % 2 == 0 { 1.0 } else { -1.0 };
                    let card_dir = v_norm(v_add(
                        v_scale(dir_xy, 0.85),
                        v_add(v_scale(side, s_sign * 0.35), [0.0, 0.0, -0.18]),
                    ));
                    let card_side = v_norm(v_cross(card_dir, [0.0, 0.0, 1.0]));
                    cards.push(LeafCardPlacement {
                        origin: pos,
                        dir: card_dir,
                        side: card_side,
                        width: card_w,
                        length: card_l,
                        arch: card_l * 0.14,
                        tip_taper: if wt > 0.72 { 0.45 } else { 0.25 },
                        order: 2,
                        phase: rng.next_f64() as f32,
                    });
                }
            }
        }
    }

    // Layered narrow conical upper whorls + fine tapered pointed leader spire so pine crowns
    // taper cleanly into a sharp evergreen apex rather than a blocky vertical brush.
    if params.leaf_density > 0.01 {
        let spire_tiers: [(f64, usize, f64, f64, f64); 3] = [
            // (z_frac, card_count, radial_tilt, width_frac, len_frac)
            (0.84, 5, 0.62, 0.21, 0.125),
            (0.895, 4, 0.46, 0.145, 0.105),
            (0.94, 4, 0.30, 0.095, 0.085),
        ];
        for (tier_idx, &(zt, count, tilt_xy, w_frac, l_frac)) in spire_tiers.iter().enumerate() {
            let cx = lean_x * zt * zt;
            let cy = lean_y * zt * zt;
            let cz = h * zt;
            let base_ang = (tier_idx as f64) * 0.78 + 0.25;
            for i in 0..count {
                let ang = base_ang + TAU * (i as f64) / (count as f64) + rng.range(-0.14, 0.14);
                let dir = v_norm([ang.cos() * tilt_xy, ang.sin() * tilt_xy, 0.58]);
                let side = [-ang.sin(), ang.cos(), 0.0];
                cards.push(LeafCardPlacement {
                    origin: [cx, cy, cz],
                    dir,
                    side,
                    width: (r_canopy * w_frac).clamp(0.09, 0.42),
                    length: (h * l_frac).clamp(0.18, 0.72),
                    arch: 0.03,
                    tip_taper: 0.78,
                    order: 2,
                    phase: rng.next_f64() as f32,
                });
            }
        }

        // Fine pointed leader spire at the very tip (z = 0.945..1.03 * h).
        let leader_base = [lean_x * 0.90, lean_y * 0.90, h * 0.945];
        for i in 0..3 {
            let ang = PI * (i as f64) / 3.0 + 0.18;
            let dir = v_norm([ang.cos() * 0.08, ang.sin() * 0.08, 0.996]);
            let side = [-ang.sin(), ang.cos(), 0.0];
            cards.push(LeafCardPlacement {
                origin: leader_base,
                dir,
                side,
                width: (r_canopy * 0.075).clamp(0.065, 0.14),
                length: (h * 0.09).clamp(0.18, 0.52),
                arch: 0.008,
                tip_taper: 0.88,
                order: 2,
                phase: rng.next_f64() as f32,
            });
        }
    }

    (tubes, cards)
}

#[allow(clippy::too_many_arguments)]
fn grow_recursive_branch(
    start: [f64; 3],
    dir: [f64; 3],
    length: f64,
    radius: f64,
    order: u32,
    max_depth: u32,
    leaf_density: f64,
    is_deadwood: bool,
    rng: &mut Rng,
    tubes: &mut Vec<BranchTube>,
    cards: &mut Vec<LeafCardPlacement>,
) {
    let segs = if order == 0 { 4 } else { 3 };
    let mut nodes = Vec::with_capacity(segs + 1);
    let mut p = start;
    let mut d = v_norm(dir);
    let mut v_acc = 0.0;
    let step_len = length / (segs as f64);
    nodes.push(BranchNode {
        pos: p,
        radius,
        v_coord: 0.0,
    });

    for s in 1..=segs {
        let t = (s as f64) / (segs as f64);
        let twist = if is_deadwood { 0.32 } else { 0.22 };
        let jitter = [
            rng.range(-twist, twist),
            rng.range(-twist, twist),
            rng.range(if is_deadwood { -0.10 } else { 0.05 }, 0.24),
        ];
        d = v_norm(v_add(d, jitter));
        let next_p = v_add(p, v_scale(d, step_len));
        v_acc += step_len / (radius * TAU).max(0.18);
        let next_r = (radius * (1.0 - 0.52 * t)).max(0.012);
        nodes.push(BranchNode {
            pos: next_p,
            radius: next_r,
            v_coord: v_acc,
        });
        p = next_p;
    }

    let tip = p;
    let tip_r = nodes.last().map_or(radius * 0.5, |n| n.radius);
    let phase = rng.next_f64() as f32;
    let mid_pos = nodes[segs / 2].pos;
    tubes.push(BranchTube {
        nodes,
        order,
        phase,
    });

    if order < max_depth {
        let children = if order == 0 {
            4
        } else if order == 1 {
            3
        } else {
            2
        };
        let (u, v) = orthonormal_frame(d);
        let base_az = rng.range(0.0, TAU);
        for c in 0..children {
            let az = base_az + TAU * (c as f64) / (children as f64) + rng.range(-0.32, 0.32);
            let spread = if order == 0 {
                rng.range(0.55, 0.92)
            } else {
                rng.range(0.45, 0.80)
            };
            let radial = v_add(v_scale(u, az.cos()), v_scale(v, az.sin()));
            let child_dir = v_norm(v_add(
                v_scale(d, 0.72),
                v_add(v_scale(radial, spread), [0.0, 0.0, 0.22]),
            ));
            let origin = if c == 0 && order >= 1 { mid_pos } else { tip };
            let child_len = length * rng.range(0.58, 0.76);
            let child_r = (tip_r * rng.range(0.68, 0.85)).max(0.012);
            grow_recursive_branch(
                origin,
                child_dir,
                child_len,
                child_r,
                order + 1,
                max_depth,
                leaf_density,
                is_deadwood,
                rng,
                tubes,
                cards,
            );
        }
    }

    // Place oriented foliage card clusters near outer branches (skip on Deadwood or density=0).
    if !is_deadwood
        && leaf_density > 0.01
        && (order >= max_depth.saturating_sub(1) || max_depth == 0)
    {
        let card_count = ((2.0 + 3.0 * leaf_density).round() as usize).clamp(1, 5);
        let card_size = (length * 0.78).clamp(0.42, 1.65);
        for i in 0..card_count {
            let az = TAU * (i as f64) / (card_count as f64) + rng.range(-0.35, 0.35);
            let tilt = rng.range(0.18, 0.65);
            let card_dir = v_norm([az.cos() * 0.85, az.sin() * 0.85, tilt]);
            let card_side = v_norm(v_cross(card_dir, [0.0, 0.0, 1.0]));
            let jitter_pos = [
                rng.range(-0.18, 0.18) * card_size,
                rng.range(-0.18, 0.18) * card_size,
                rng.range(-0.08, 0.18) * card_size,
            ];
            cards.push(LeafCardPlacement {
                origin: v_add(tip, jitter_pos),
                dir: card_dir,
                side: card_side,
                width: card_size * rng.range(0.85, 1.15),
                length: card_size * rng.range(0.90, 1.20),
                arch: card_size * 0.16,
                tip_taper: 0.0,
                order: order + 1,
                phase: rng.next_f64() as f32,
            });
        }
    }
}

fn build_oak_or_deadwood_skeleton(
    params: &FoliageParams,
    is_deadwood: bool,
    rng: &mut Rng,
) -> (Vec<BranchTube>, Vec<LeafCardPlacement>) {
    let h = f64::from(params.height);
    let r_canopy = f64::from(params.canopy_radius);
    let mut tubes = Vec::new();
    let mut cards = Vec::new();

    // Flared gnarled trunk rising to 38% height before major bough fork.
    let trunk_h = h * if is_deadwood { 0.44 } else { 0.38 };
    let base_r = (h * 0.068).clamp(0.09, r_canopy * 0.24);
    let trunk_steps = 5usize;
    let mut trunk_nodes = Vec::with_capacity(trunk_steps + 1);
    let mut p = [0.0, 0.0, 0.0];
    let mut v_acc = 0.0;
    let lean_x = rng.range(-0.06, 0.06) * h;
    let lean_y = rng.range(-0.06, 0.06) * h;

    for i in 0..=trunk_steps {
        let t = (i as f64) / (trunk_steps as f64);
        let z = t * trunk_h;
        let x = lean_x * t + (t * PI).sin() * 0.03 * h * if is_deadwood { 1.4 } else { 0.8 };
        let y = lean_y * t;
        let next_p = [x, y, z];
        if i > 0 {
            v_acc += v_len(v_sub(next_p, p)) / (base_r * TAU).max(0.25);
        }
        p = next_p;
        let root_flare = if i == 0 {
            1.45
        } else if i == 1 {
            1.15
        } else {
            1.0
        };
        let r = (base_r * (1.0 - 0.35 * t) * root_flare).max(0.03);
        trunk_nodes.push(BranchNode {
            pos: p,
            radius: r,
            v_coord: v_acc,
        });
    }
    let crown_fork = p;
    let fork_r = trunk_nodes.last().map_or(base_r * 0.65, |n| n.radius);
    tubes.push(BranchTube {
        nodes: trunk_nodes,
        order: 0,
        phase: rng.next_f64() as f32,
    });

    // Primary boughs radiating out from the fork.
    let bough_count = if is_deadwood { 4 } else { 5 };
    let max_depth = params.branch_depth.clamp(1, 3);
    let primary_len = (h - trunk_h) * 0.56;
    let base_az = rng.range(0.0, TAU);
    for i in 0..bough_count {
        let az = base_az + TAU * (i as f64) / (bough_count as f64) + rng.range(-0.24, 0.24);
        let elev = if i == 0 {
            rng.range(0.85, 1.15)
        } else {
            rng.range(0.55, 0.88)
        };
        let dir = v_norm([az.cos() * 0.72, az.sin() * 0.72, elev]);
        grow_recursive_branch(
            crown_fork,
            dir,
            primary_len * rng.range(0.85, 1.12),
            fork_r * rng.range(0.58, 0.72),
            1,
            max_depth,
            f64::from(params.leaf_density),
            is_deadwood,
            rng,
            &mut tubes,
            &mut cards,
        );
    }

    (tubes, cards)
}

fn build_shrub_skeleton(
    params: &FoliageParams,
    rng: &mut Rng,
) -> (Vec<BranchTube>, Vec<LeafCardPlacement>) {
    let h = f64::from(params.height);
    let r = f64::from(params.canopy_radius);
    let mut tubes = Vec::new();
    let mut cards = Vec::new();

    let stems = 5usize;
    let max_depth = params.branch_depth.clamp(1, 2);
    let base_az = rng.range(0.0, TAU);
    for i in 0..stems {
        let az = base_az + TAU * (i as f64) / (stems as f64) + rng.range(-0.28, 0.28);
        let stem_dir = v_norm([az.cos() * 0.62, az.sin() * 0.62, rng.range(0.65, 0.95)]);
        let stem_len = h * rng.range(0.45, 0.62);
        let stem_r = (r * 0.045).clamp(0.015, 0.06);
        grow_recursive_branch(
            [az.cos() * r * 0.08, az.sin() * r * 0.08, 0.0],
            stem_dir,
            stem_len,
            stem_r,
            0,
            max_depth,
            f64::from(params.leaf_density),
            false,
            rng,
            &mut tubes,
            &mut cards,
        );
    }

    (tubes, cards)
}

fn build_grass_skeleton(
    params: &FoliageParams,
    rng: &mut Rng,
) -> (Vec<BranchTube>, Vec<LeafCardPlacement>) {
    let h = f64::from(params.height);
    let r = f64::from(params.canopy_radius);
    let mut cards = Vec::new();

    // Dense rosette of arching grass card tufts pinned firmly at z = 0.0.
    let card_count = ((5.0 + 7.0 * f64::from(params.leaf_density)).round() as usize).clamp(4, 12);
    for i in 0..card_count {
        let az = TAU * (i as f64) / (card_count as f64) + rng.range(-0.22, 0.22);
        let rad = r * rng.range(0.04, 0.26);
        let origin = [az.cos() * rad, az.sin() * rad, 0.0];
        let dir = v_norm([az.cos() * 0.35, az.sin() * 0.35, 0.94]);
        let side = [-az.sin(), az.cos(), 0.0];
        cards.push(LeafCardPlacement {
            origin,
            dir,
            side,
            width: r * rng.range(0.62, 0.88),
            length: h * rng.range(0.82, 1.12),
            arch: r * rng.range(0.18, 0.34),
            tip_taper: 0.0,
            order: 1,
            phase: rng.next_f64() as f32,
        });
    }

    (Vec::new(), cards)
}

// ============================================================================
// PolyMesh Emission (Tubes + Arched Leaf Cards + Wind-Weight Vertex Colors)
// ============================================================================

fn emit_branch_tube(
    mesh: &mut PolyMesh,
    tube: &BranchTube,
    sides: usize,
    height: f64,
    canopy_radius: f64,
) -> Result<(), ModelError> {
    if tube.nodes.len() < 2 || sides < 3 {
        return Ok(());
    }

    let mut ring_verts: Vec<Vec<VertexId>> = Vec::with_capacity(tube.nodes.len());
    let mut ring_colors: Vec<Vec<[f32; 4]>> = Vec::with_capacity(tube.nodes.len());

    // Parallel-transport (Bishop) frame along the branch spine so tube rings never twist.
    let t0 = v_norm(v_sub(tube.nodes[1].pos, tube.nodes[0].pos));
    let (mut u, mut v) = orthonormal_frame(t0);

    for (ni, node) in tube.nodes.iter().enumerate() {
        let tangent = if ni == 0 {
            t0
        } else if ni + 1 == tube.nodes.len() {
            v_norm(v_sub(node.pos, tube.nodes[ni - 1].pos))
        } else {
            v_norm(v_sub(tube.nodes[ni + 1].pos, tube.nodes[ni - 1].pos))
        };
        if ni > 0 {
            // Project previous u perpendicular to new tangent.
            let proj = v_sub(u, v_scale(tangent, v_dot(u, tangent)));
            if v_len(proj) > 1e-6 {
                u = v_norm(proj);
                v = v_norm(v_cross(tangent, u));
            } else {
                let (nu, nv) = orthonormal_frame(tangent);
                u = nu;
                v = nv;
            }
        }

        let mut vids = Vec::with_capacity(sides);
        let mut cols = Vec::with_capacity(sides);
        for s in 0..sides {
            let ang = TAU * (s as f64) / (sides as f64);
            let offset = v_add(
                v_scale(u, ang.cos() * node.radius),
                v_scale(v, ang.sin() * node.radius),
            );
            let p = v_add(node.pos, offset);
            // Clamp root ring strictly onto z >= 0.0 so ground anchoring is exact.
            let p_clamped = if tube.order == 0 && ni == 0 {
                [p[0], p[1], 0.0]
            } else {
                p
            };
            let vid = add_vertex(mesh, to_f32_3(p_clamped))?;
            vids.push(vid);
            cols.push(compute_wind_color(
                p_clamped,
                height,
                canopy_radius,
                tube.order,
                false,
                0.0,
                tube.phase,
            ));
        }
        ring_verts.push(vids);
        ring_colors.push(cols);
    }

    // Emit two triangles per quad strip between adjacent rings so curved branches are always
    // strictly planar and triangulate/export cleanly.
    for ni in 0..(tube.nodes.len() - 1) {
        let v0 = tube.nodes[ni].v_coord as f32;
        let v1 = tube.nodes[ni + 1].v_coord as f32;
        for s in 0..sides {
            let s_next = (s + 1) % sides;
            let u0 = (s as f32) / (sides as f32);
            let u1 = ((s + 1) as f32) / (sides as f32);

            let a = ring_verts[ni][s];
            let b = ring_verts[ni][s_next];
            let c = ring_verts[ni + 1][s_next];
            let d = ring_verts[ni + 1][s];

            let ca = ring_colors[ni][s];
            let cb = ring_colors[ni][s_next];
            let cc = ring_colors[ni + 1][s_next];
            let cd = ring_colors[ni + 1][s];

            let f1 = add_face(mesh, vec![a, b, c], vec![[u0, v0], [u1, v0], [u1, v1]], 0)?;
            if let Some(face) = mesh.faces.get_mut(&f1) {
                face.shading = FaceShading::Smooth;
            }
            mesh.game_attributes.colors.insert(f1, vec![ca, cb, cc]);

            let f2 = add_face(mesh, vec![a, c, d], vec![[u0, v0], [u1, v1], [u0, v1]], 0)?;
            if let Some(face) = mesh.faces.get_mut(&f2) {
                face.shading = FaceShading::Smooth;
            }
            mesh.game_attributes.colors.insert(f2, vec![ca, cc, cd]);
        }
    }

    // Cap tip cleanly with planar fan triangles to seal branch ends.
    let last_ring = ring_verts.last().unwrap();
    let last_cols = ring_colors.last().unwrap();
    if last_ring.len() >= 3 {
        let a = last_ring[0];
        let ca = last_cols[0];
        for i in 1..(last_ring.len() - 1) {
            let b = last_ring[i];
            let c = last_ring[i + 1];
            let fid = add_face(
                mesh,
                vec![a, b, c],
                vec![[0.5, 0.5], [0.7, 0.5], [0.5, 0.7]],
                0,
            )?;
            mesh.game_attributes
                .colors
                .insert(fid, vec![ca, last_cols[i], last_cols[i + 1]]);
        }
    }
    Ok(())
}

fn emit_leaf_card(
    mesh: &mut PolyMesh,
    card: &LeafCardPlacement,
    length_segs: usize,
    height: f64,
    canopy_radius: f64,
) -> Result<(), ModelError> {
    let dir = v_norm(card.dir);
    let side = v_norm(card.side);
    let normal = v_norm(v_cross(side, dir));
    let half_w = card.width * 0.5;
    let segs = length_segs.max(1);

    let mut rows: Vec<[VertexId; 2]> = Vec::with_capacity(segs + 1);
    let mut row_cols: Vec<[[f32; 4]; 2]> = Vec::with_capacity(segs + 1);

    for i in 0..=segs {
        let t = (i as f64) / (segs as f64);
        // Gentle downward parabolic arch along the card normal, plus optional tip taper for
        // narrow pointed conifer spires (clamped so triangles remain strictly non-degenerate).
        let arch_off = -card.arch * t * t;
        let taper = (1.0 - card.tip_taper.clamp(0.0, 0.94) * t * t).max(0.06);
        let hw = (half_w * taper).max(0.012);
        let center = v_add(
            card.origin,
            v_add(v_scale(dir, card.length * t), v_scale(normal, arch_off)),
        );
        let left = v_sub(center, v_scale(side, hw));
        let right = v_add(center, v_scale(side, hw));

        let v_l = add_vertex(mesh, to_f32_3(left))?;
        let v_r = add_vertex(mesh, to_f32_3(right))?;
        let c_l = compute_wind_color(left, height, canopy_radius, card.order, true, t, card.phase);
        let c_r = compute_wind_color(
            right,
            height,
            canopy_radius,
            card.order,
            true,
            t,
            card.phase,
        );
        rows.push([v_l, v_r]);
        row_cols.push([c_l, c_r]);
    }

    for i in 0..segs {
        // glTF V=0 is top of image (leaf tip at t=1 -> v=0, stem base at t=0 -> v=1).
        let v0 = (1.0 - (i as f64) / (segs as f64)) as f32;
        let v1 = (1.0 - ((i + 1) as f64) / (segs as f64)) as f32;
        let (a, b, c, d) = (rows[i][0], rows[i][1], rows[i + 1][1], rows[i + 1][0]);
        let (ca, cb, cc, cd) = (
            row_cols[i][0],
            row_cols[i][1],
            row_cols[i + 1][1],
            row_cols[i + 1][0],
        );
        let f1 = add_face(
            mesh,
            vec![a, b, c],
            vec![[0.0, v0], [1.0, v0], [1.0, v1]],
            1,
        )?;
        if let Some(face) = mesh.faces.get_mut(&f1) {
            face.shading = FaceShading::Smooth;
        }
        mesh.game_attributes.colors.insert(f1, vec![ca, cb, cc]);

        let f2 = add_face(
            mesh,
            vec![a, c, d],
            vec![[0.0, v0], [1.0, v1], [0.0, v1]],
            1,
        )?;
        if let Some(face) = mesh.faces.get_mut(&f2) {
            face.shading = FaceShading::Smooth;
        }
        mesh.game_attributes.colors.insert(f2, vec![ca, cc, cd]);
    }
    Ok(())
}

fn build_impostor_cross_cards(
    height: f64,
    radius: f64,
    phase: f32,
) -> Result<PolyMesh, ModelError> {
    let mut mesh = PolyMesh::default();
    let half_w = radius.max(height * 0.22);

    // 3 vertical crossed billboard planes at 0°, 60°, 120° so silhouette holds from any yaw.
    for plane in 0..3 {
        let ang = PI * (plane as f64) / 3.0;
        let sx = ang.cos() * half_w;
        let sy = ang.sin() * half_w;

        let p0 = [-sx, -sy, 0.0];
        let p1 = [sx, sy, 0.0];
        let p2 = [sx, sy, height];
        let p3 = [-sx, -sy, height];

        let v0 = add_vertex(&mut mesh, to_f32_3(p0))?;
        let v1 = add_vertex(&mut mesh, to_f32_3(p1))?;
        let v2 = add_vertex(&mut mesh, to_f32_3(p2))?;
        let v3 = add_vertex(&mut mesh, to_f32_3(p3))?;

        let uvs = vec![[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]];
        let cols = vec![
            compute_wind_color(p0, height, radius, 0, false, 0.0, phase),
            compute_wind_color(p1, height, radius, 0, false, 0.0, phase),
            compute_wind_color(p2, height, radius, 2, true, 1.0, phase),
            compute_wind_color(p3, height, radius, 2, true, 1.0, phase),
        ];
        let fid = add_face(&mut mesh, vec![v0, v1, v2, v3], uvs, 2)?;
        if let Some(face) = mesh.faces.get_mut(&fid) {
            face.shading = FaceShading::Flat;
        }
        mesh.game_attributes.colors.insert(fid, cols);
    }
    rebuild_edges_with_boundary(&mut mesh)?;
    Ok(mesh)
}

// ============================================================================
// Procedural Leaf-Card Atlas (RGBA8 Albedo + RGB8 Tangent Normal) & Impostor PNG
// ============================================================================

fn encode_rgba_png(res: u32, rgba: &[u8]) -> Result<Vec<u8>, ModelError> {
    let mut bytes = Vec::with_capacity((rgba.len() / 4).max(256));
    {
        let mut encoder = png::Encoder::new(&mut bytes, res, res);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder
            .write_header()
            .map_err(|e| invalid(format!("foliage PNG header failed: {e}")))?;
        writer
            .write_image_data(rgba)
            .map_err(|e| invalid(format!("foliage PNG encode failed: {e}")))?;
    }
    Ok(bytes)
}

fn encode_rgb_png(res: u32, rgb: &[u8]) -> Result<Vec<u8>, ModelError> {
    let mut bytes = Vec::with_capacity((rgb.len() / 4).max(256));
    {
        let mut encoder = png::Encoder::new(&mut bytes, res, res);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder
            .write_header()
            .map_err(|e| invalid(format!("foliage normal PNG header failed: {e}")))?;
        writer
            .write_image_data(rgb)
            .map_err(|e| invalid(format!("foliage normal PNG encode failed: {e}")))?;
    }
    Ok(bytes)
}

#[inline]
fn hash2d(x: i32, y: i32, seed: u64) -> f64 {
    let h = splitmix64(
        seed ^ (x as i64 as u64).wrapping_mul(0x517C_C1B7_2722_0A95)
            ^ (y as i64 as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15),
    );
    ((h >> 11) as f64) / ((1u64 << 53) as f64)
}

#[inline]
fn seg_dist(px: f64, py: f64, ax: f64, ay: f64, bx: f64, by: f64) -> (f64, f64) {
    let abx = bx - ax;
    let aby = by - ay;
    let apx = px - ax;
    let apy = py - ay;
    let len2 = abx * abx + aby * aby;
    let t = if len2 > 1e-12 {
        ((apx * abx + apy * aby) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let dx = apx - abx * t;
    let dy = apy - aby * t;
    ((dx * dx + dy * dy).sqrt(), t)
}

/// Evaluate one procedural leaf-card texel at normalized `(u, v)` (`v = 0` top tip, `v = 1` base stem).
/// Returns `(rgb, alpha, height_in_0_1)`.
fn eval_leaf_texel(species: FoliageSpecies, u: f64, v: f64, seed: u64) -> ([f64; 3], u8, f64) {
    let noise = hash2d((u * 32.0) as i32, (v * 32.0) as i32, seed) * 0.08 - 0.04;
    match species {
        FoliageSpecies::PineTree => {
            // Central woody twig + 14 pairs of crisp angled evergreen pine needles.
            let (stem_d, stem_t) = seg_dist(u, v, 0.5, 0.96, 0.5, 0.10);
            if stem_d < 0.022 * (1.0 - 0.5 * stem_t) {
                let shade = 0.75 + 0.25 * (1.0 - stem_d / 0.022);
                return ([0.30 * shade, 0.21 * shade, 0.14 * shade], 255, 0.55);
            }
            let mut best_needle = 0.0f64;
            for i in 0..14 {
                let ft = (i as f64) / 13.0;
                let ay = 0.88 - ft * 0.74;
                let needle_len = 0.34 * (1.0 - 0.55 * (ft - 0.25).abs()).clamp(0.32, 1.0);
                let dy = -0.14 - 0.06 * ft;
                for side in [-1.0, 1.0] {
                    let bx = 0.5 + side * needle_len;
                    let by = ay + dy;
                    let (d, t) = seg_dist(u, v, 0.5, ay, bx, by);
                    let half_w = 0.026 * (1.0 - 0.65 * t);
                    if d < half_w {
                        let profile = (1.0 - d / half_w).clamp(0.0, 1.0);
                        let shade = 0.72 + 0.28 * t;
                        best_needle = best_needle.max(profile * shade);
                    }
                }
            }
            if best_needle > 0.08 {
                let g = (0.34 + 0.22 * best_needle + noise).clamp(0.08, 0.85);
                let r = (0.14 + 0.10 * best_needle + noise * 0.5).clamp(0.04, 0.55);
                let b = (0.15 + 0.08 * best_needle).clamp(0.04, 0.50);
                return ([r, g, b], 255, 0.35 + 0.60 * best_needle);
            }
            ([0.14, 0.26, 0.13], 0, 0.0)
        }
        FoliageSpecies::GnarledOak | FoliageSpecies::Deadwood => {
            // Sprig of 5 lobed oak leaves with central vein ridges.
            let (stem_d, _) = seg_dist(u, v, 0.5, 0.96, 0.5, 0.28);
            let mut in_leaf = false;
            let mut leaf_h = 0.0f64;
            let mut leaf_tint = 0.0f64;

            let leaves: [(f64, f64, f64, f64, f64); 5] = [
                (0.50, 0.26, 0.0, 0.24, 0.16),
                (0.30, 0.44, -0.62, 0.23, 0.15),
                (0.70, 0.44, 0.62, 0.23, 0.15),
                (0.32, 0.70, -0.82, 0.21, 0.14),
                (0.68, 0.70, 0.82, 0.21, 0.14),
            ];
            for (li, &(cx, cy, rot, rx, ry)) in leaves.iter().enumerate() {
                let dx = u - cx;
                let dy = v - cy;
                let (sr, cr) = rot.sin_cos();
                let lx = dx * cr + dy * sr;
                let ly = -dx * sr + dy * cr;
                let ang = ly.atan2(lx);
                // Oak-leaf sinusoidal lobe modulation.
                let lobe = 1.0 + 0.16 * (ang * 5.0).cos();
                let nx = lx / (rx * lobe);
                let ny = ly / (ry * lobe);
                let r2 = nx * nx + ny * ny;
                if r2 <= 1.0 {
                    in_leaf = true;
                    let dome = (1.0 - r2).sqrt();
                    let vein = (-((lx * 18.0).abs())).exp() * 0.22;
                    let h_val = (0.30 + 0.55 * dome + vein).clamp(0.0, 1.0);
                    if h_val > leaf_h {
                        leaf_h = h_val;
                        leaf_tint = ((li as f64) * 0.06) - 0.12;
                    }
                }
            }

            if in_leaf {
                let r = (0.22 + 0.16 * leaf_h + leaf_tint * 0.4 + noise).clamp(0.08, 0.80);
                let g = (0.40 + 0.26 * leaf_h + leaf_tint * 0.3 + noise).clamp(0.14, 0.90);
                let b = (0.14 + 0.08 * leaf_h).clamp(0.05, 0.50);
                return ([r, g, b], 255, leaf_h);
            }
            if stem_d < 0.020 {
                return ([0.28, 0.20, 0.13], 255, 0.45);
            }
            ([0.18, 0.30, 0.12], 0, 0.0)
        }
        FoliageSpecies::Shrub => {
            // Dense cluster of 7 bright ovate woodland shrub leaves.
            let leaves: [(f64, f64, f64, f64, f64); 7] = [
                (0.50, 0.22, 0.0, 0.19, 0.15),
                (0.28, 0.36, -0.55, 0.18, 0.14),
                (0.72, 0.36, 0.55, 0.18, 0.14),
                (0.24, 0.62, -0.85, 0.18, 0.14),
                (0.76, 0.62, 0.85, 0.18, 0.14),
                (0.46, 0.54, -0.18, 0.20, 0.15),
                (0.56, 0.76, 0.22, 0.18, 0.13),
            ];
            let mut best_h = 0.0f64;
            for &(cx, cy, rot, rx, ry) in &leaves {
                let dx = u - cx;
                let dy = v - cy;
                let (sr, cr) = rot.sin_cos();
                let lx = dx * cr + dy * sr;
                let ly = -dx * sr + dy * cr;
                let r2 = (lx / rx).powi(2) + (ly / ry).powi(2);
                if r2 <= 1.0 {
                    let h = 0.32 + 0.62 * (1.0 - r2).sqrt();
                    best_h = best_h.max(h);
                }
            }
            if best_h > 0.0 {
                let r = (0.20 + 0.18 * best_h + noise).clamp(0.08, 0.82);
                let g = (0.44 + 0.28 * best_h + noise).clamp(0.16, 0.92);
                let b = (0.16 + 0.10 * best_h).clamp(0.05, 0.55);
                return ([r, g, b], 255, best_h);
            }
            let (stem_d, _) = seg_dist(u, v, 0.5, 0.96, 0.5, 0.35);
            if stem_d < 0.018 {
                return ([0.26, 0.20, 0.14], 255, 0.42);
            }
            ([0.16, 0.32, 0.13], 0, 0.0)
        }
        FoliageSpecies::GrassClump => {
            // 7 arched tapering grass blades springing from bottom base (v = 0.98) toward top tips.
            let blades = [
                (0.50, 0.98, 0.48, 0.08, 0.048),
                (0.42, 0.98, 0.22, 0.14, 0.045),
                (0.58, 0.98, 0.78, 0.14, 0.045),
                (0.35, 0.98, 0.10, 0.28, 0.042),
                (0.65, 0.98, 0.90, 0.28, 0.042),
                (0.46, 0.98, 0.34, 0.18, 0.040),
                (0.54, 0.98, 0.66, 0.18, 0.040),
            ];
            let mut best_h = 0.0f64;
            let mut best_t = 0.0f64;
            for &(ax, ay, bx, by, w0) in &blades {
                let (d, t) = seg_dist(u, v, ax, ay, bx, by);
                let half_w = w0 * (1.0 - 0.84 * t);
                if d < half_w {
                    let ridge = 1.0 - (d / half_w).clamp(0.0, 1.0);
                    let h = 0.25 + 0.70 * ridge;
                    if h > best_h {
                        best_h = h;
                        best_t = t;
                    }
                }
            }
            if best_h > 0.0 {
                let r = (0.18 + 0.24 * best_t + noise).clamp(0.08, 0.85);
                let g = (0.36 + 0.34 * best_t + 0.08 * best_h + noise).clamp(0.15, 0.92);
                let b = (0.12 + 0.08 * best_t).clamp(0.04, 0.45);
                return ([r, g, b], 255, best_h);
            }
            ([0.18, 0.34, 0.12], 0, 0.0)
        }
    }
}

fn generate_leaf_atlas(
    species: FoliageSpecies,
    resolution: u32,
    seed: u64,
) -> Result<FoliageAtlas, ModelError> {
    let res = resolution as usize;
    let total = res * res;
    let mut rgba = vec![0u8; total * 4];
    let mut height = vec![0.0f64; total];
    let mut opaque_count = 0usize;

    for y in 0..res {
        let v = (y as f64 + 0.5) / (res as f64);
        for x in 0..res {
            let u = (x as f64 + 0.5) / (res as f64);
            let (rgb, alpha, h) = eval_leaf_texel(species, u, v, seed);
            let idx = y * res + x;
            let off = idx * 4;
            rgba[off] = (rgb[0].clamp(0.0, 1.0) * 255.0).round() as u8;
            rgba[off + 1] = (rgb[1].clamp(0.0, 1.0) * 255.0).round() as u8;
            rgba[off + 2] = (rgb[2].clamp(0.0, 1.0) * 255.0).round() as u8;
            rgba[off + 3] = alpha;
            height[idx] = h;
            if alpha >= 128 {
                opaque_count += 1;
            }
        }
    }

    // Derive tangent-space normal map from height field using central differences.
    let mut normal_rgb = vec![0u8; total * 3];
    let strength = 2.4f64;
    for y in 0..res {
        let ym = y.saturating_sub(1);
        let yp = (y + 1).min(res - 1);
        for x in 0..res {
            let xm = x.saturating_sub(1);
            let xp = (x + 1).min(res - 1);
            let dh_dx = (height[y * res + xp] - height[y * res + xm]) * strength;
            let dh_dy = (height[yp * res + x] - height[ym * res + x]) * strength;
            let n = v_norm([-dh_dx, -dh_dy, 1.0]);
            let off = (y * res + x) * 3;
            normal_rgb[off] = ((n[0] * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0).round() as u8;
            normal_rgb[off + 1] = ((n[1] * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0).round() as u8;
            normal_rgb[off + 2] = ((n[2] * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0).round() as u8;
        }
    }

    let albedo_png = encode_rgba_png(resolution, &rgba)?;
    let normal_png = encode_rgb_png(resolution, &normal_rgb)?;
    let alpha_coverage = (opaque_count as f32) / (total.max(1) as f32);

    Ok(FoliageAtlas {
        resolution,
        albedo_png,
        normal_png,
        alpha_coverage,
    })
}

fn generate_impostor_albedo(
    species: FoliageSpecies,
    resolution: u32,
    seed: u64,
) -> Result<Vec<u8>, ModelError> {
    let res = resolution as usize;
    let mut rgba = vec![0u8; res * res * 4];
    for y in 0..res {
        let v = (y as f64 + 0.5) / (res as f64); // 0 = top, 1 = root
        for x in 0..res {
            let u = (x as f64 + 0.5) / (res as f64);
            let dx = u - 0.5;
            let n = hash2d(x as i32 / 2, y as i32 / 2, seed ^ 0x55AA) * 0.12;
            let (rgb, alpha) = match species {
                FoliageSpecies::PineTree => {
                    let cone_w = (0.04 + 0.42 * v).min(0.44);
                    let tier_notch = 1.0 - 0.14 * ((v * 6.0).fract());
                    if v < 0.84 && dx.abs() < cone_w * tier_notch {
                        (
                            [0.15 + n * 0.4, 0.34 + (1.0 - v) * 0.14 + n * 0.5, 0.16],
                            255,
                        )
                    } else if v >= 0.80 && dx.abs() < 0.06 {
                        ([0.30, 0.21, 0.14], 255)
                    } else {
                        ([0.14, 0.28, 0.14], 0)
                    }
                }
                FoliageSpecies::GnarledOak => {
                    let r_crown = ((dx / 0.42).powi(2) + ((v - 0.36) / 0.32).powi(2)).sqrt();
                    if r_crown < 0.92 + n * 0.4 {
                        (
                            [0.22 + n * 0.5, 0.44 + (1.0 - v) * 0.12 + n * 0.4, 0.15],
                            255,
                        )
                    } else if v >= 0.52 && dx.abs() < 0.08 * (1.0 + 0.4 * (v - 0.52)) {
                        ([0.32, 0.23, 0.15], 255)
                    } else {
                        ([0.20, 0.36, 0.14], 0)
                    }
                }
                FoliageSpecies::Deadwood => {
                    let trunk = v >= 0.16 && dx.abs() < 0.07 * (0.5 + 0.7 * v);
                    let (d1, _) = seg_dist(u, v, 0.5, 0.48, 0.18, 0.22);
                    let (d2, _) = seg_dist(u, v, 0.5, 0.42, 0.82, 0.20);
                    if trunk || d1 < 0.032 || d2 < 0.030 {
                        ([0.44 + n * 0.3, 0.41 + n * 0.3, 0.38 + n * 0.3], 255)
                    } else {
                        ([0.40, 0.38, 0.36], 0)
                    }
                }
                FoliageSpecies::Shrub => {
                    let r_bush = ((dx / 0.44).powi(2) + ((v - 0.58) / 0.38).powi(2)).sqrt();
                    if r_bush < 0.92 + n * 0.5 {
                        (
                            [0.20 + n * 0.5, 0.48 + (1.0 - v) * 0.12 + n * 0.4, 0.17],
                            255,
                        )
                    } else {
                        ([0.18, 0.38, 0.15], 0)
                    }
                }
                FoliageSpecies::GrassClump => {
                    let (rgb, a, _) = eval_leaf_texel(FoliageSpecies::GrassClump, u, v, seed);
                    (rgb, a)
                }
            };
            let off = (y * res + x) * 4;
            rgba[off] = (rgb[0].clamp(0.0, 1.0) * 255.0).round() as u8;
            rgba[off + 1] = (rgb[1].clamp(0.0, 1.0) * 255.0).round() as u8;
            rgba[off + 2] = (rgb[2].clamp(0.0, 1.0) * 255.0).round() as u8;
            rgba[off + 3] = alpha;
        }
    }
    encode_rgba_png(resolution, &rgba)
}

fn bark_color_for_species(species: FoliageSpecies) -> [f32; 4] {
    match species {
        FoliageSpecies::PineTree => [0.34, 0.22, 0.15, 1.0],
        FoliageSpecies::GnarledOak => [0.30, 0.22, 0.16, 1.0],
        FoliageSpecies::Deadwood => [0.46, 0.43, 0.39, 1.0],
        FoliageSpecies::Shrub => [0.28, 0.21, 0.14, 1.0],
        FoliageSpecies::GrassClump => [0.24, 0.34, 0.16, 1.0],
    }
}

/// Generate a complete, deterministic procedural vegetation asset (LOD0 mesh, LOD1 mesh,
/// cross-card billboard impostor, baked `COLOR_0` wind weights, and procedural RGBA8 albedo
/// + tangent-space normal atlases).
pub fn generate_foliage(params: &FoliageParams) -> Result<FoliageAsset, ModelError> {
    validate_params(params)?;
    let mut rng = Rng::new(params.seed ^ ((params.species as u64).wrapping_mul(0x9E37_79B9)));

    let (tubes, cards) = match params.species {
        FoliageSpecies::PineTree => build_pine_skeleton(params, &mut rng),
        FoliageSpecies::GnarledOak => build_oak_or_deadwood_skeleton(params, false, &mut rng),
        FoliageSpecies::Deadwood => build_oak_or_deadwood_skeleton(params, true, &mut rng),
        FoliageSpecies::Shrub => build_shrub_skeleton(params, &mut rng),
        FoliageSpecies::GrassClump => build_grass_skeleton(params, &mut rng),
    };

    let h = f64::from(params.height);
    let r = f64::from(params.canopy_radius);

    // 1. Build LOD0 mesh.
    let mut lod0 = PolyMesh::default();
    let mut branch_segments = 0usize;
    for tube in &tubes {
        let sides = if tube.order == 0 {
            7
        } else if tube.order == 1 {
            5
        } else {
            4
        };
        emit_branch_tube(&mut lod0, tube, sides, h, r)?;
        branch_segments += tube.nodes.len().saturating_sub(1);
    }
    let card_segs_lod0 = if params.species == FoliageSpecies::GrassClump {
        3
    } else {
        2
    };
    for card in &cards {
        emit_leaf_card(&mut lod0, card, card_segs_lod0, h, r)?;
    }
    rebuild_edges_with_boundary(&mut lod0)?;
    lod0.game_attributes.validate(&lod0)?;

    // 2. Build LOD1 mesh (coarser branch rings, drop deepest twigs, fewer slightly larger cards).
    let mut lod1 = PolyMesh::default();
    for tube in &tubes {
        if tube.order >= 2 {
            continue;
        }
        let sides = if tube.order == 0 { 4 } else { 3 };
        emit_branch_tube(&mut lod1, tube, sides, h, r)?;
    }
    for (ci, card) in cards.iter().enumerate() {
        if ci % 2 != 0 && cards.len() > 4 {
            continue;
        }
        let mut scaled = card.clone();
        scaled.width *= 1.18;
        scaled.length *= 1.12;
        emit_leaf_card(&mut lod1, &scaled, 1, h, r)?;
    }
    rebuild_edges_with_boundary(&mut lod1)?;
    lod1.game_attributes.validate(&lod1)?;

    // Compute actual bounds and root/crown wind telemetry on LOD0.
    let mut max_z = 0.0f32;
    let mut max_r = 0.0f32;
    for &p in lod0.vertices.values() {
        max_z = max_z.max(p[2]);
        max_r = max_r.max((p[0] * p[0] + p[1] * p[1]).sqrt());
    }
    let mut root_wind_min = 1.0f32;
    let mut crown_wind_max = 0.0f32;
    let z_root_thresh = (max_z * 0.04).max(0.02);
    let z_crown_thresh = max_z * 0.75;
    for (fid, face) in &lod0.faces {
        if let Some(cols) = lod0.game_attributes.colors.get(fid) {
            for (&vid, col) in face.vertices.iter().zip(cols.iter()) {
                if let Some(&pos) = lod0.vertices.get(&vid) {
                    if pos[2] <= z_root_thresh {
                        root_wind_min = root_wind_min.min(col[0]);
                    }
                    if pos[2] >= z_crown_thresh {
                        crown_wind_max = crown_wind_max.max(col[0]);
                    }
                }
            }
        }
    }
    if root_wind_min > 0.99 {
        root_wind_min = 0.0;
    }

    // 3. Build cross-card billboard impostor.
    let impostor_mesh = build_impostor_cross_cards(
        f64::from(max_z.max(params.height * 0.5)),
        f64::from(max_r.max(params.canopy_radius * 0.45)),
        rng.next_f64() as f32,
    )?;
    impostor_mesh.game_attributes.validate(&impostor_mesh)?;

    // 4. Generate procedural leaf atlas (RGBA8 albedo + RGB8 normal) & impostor RGBA8 PNG.
    let atlas = generate_leaf_atlas(params.species, params.texture_resolution, params.seed)?;
    let impostor_albedo_png =
        generate_impostor_albedo(params.species, params.texture_resolution, params.seed)?;

    let slug = params.species.as_str();
    let leaf_albedo_uri = format!("{slug}_leaf_albedo.png");
    let leaf_normal_uri = format!("{slug}_leaf_normal.png");
    let impostor_uri = format!("{slug}_impostor_albedo.png");

    let mut embedded_textures = EmbeddedTextures::default();
    embedded_textures.insert(leaf_albedo_uri.clone(), atlas.albedo_png.clone());
    embedded_textures.insert(leaf_normal_uri.clone(), atlas.normal_png.clone());
    embedded_textures.insert(impostor_uri.clone(), impostor_albedo_png.clone());

    let mut materials = BTreeMap::new();
    materials.insert(
        0,
        Material {
            name: Some(format!("{slug}_bark")),
            base_color: bark_color_for_species(params.species),
            metallic: 0.0,
            roughness: 0.90,
            double_sided: false,
            ..Material::default()
        },
    );
    materials.insert(
        1,
        Material {
            name: Some(format!("{slug}_foliage_cards")),
            base_color: [1.0, 1.0, 1.0, 1.0],
            metallic: 0.0,
            roughness: 0.68,
            double_sided: true,
            alpha_mode: Some(AlphaMode::Mask),
            alpha_cutoff: 0.45,
            base_color_texture: Some(TextureReference {
                uri: leaf_albedo_uri,
                tex_coord: 0,
            }),
            normal_texture: Some(TextureReference {
                uri: leaf_normal_uri,
                tex_coord: 0,
            }),
            ..Material::default()
        },
    );
    materials.insert(
        2,
        Material {
            name: Some(format!("{slug}_impostor")),
            base_color: [1.0, 1.0, 1.0, 1.0],
            metallic: 0.0,
            roughness: 0.78,
            double_sided: true,
            alpha_mode: Some(AlphaMode::Mask),
            alpha_cutoff: 0.40,
            base_color_texture: Some(TextureReference {
                uri: impostor_uri,
                tex_coord: 0,
            }),
            ..Material::default()
        },
    );

    let stats = FoliageStats {
        species: params.species,
        lod0_vertices: lod0.vertices.len(),
        lod0_faces: lod0.faces.len(),
        lod1_vertices: lod1.vertices.len(),
        lod1_faces: lod1.faces.len(),
        impostor_vertices: impostor_mesh.vertices.len(),
        impostor_faces: impostor_mesh.faces.len(),
        branch_segments,
        leaf_cards: cards.len(),
        actual_height: max_z,
        actual_radius: max_r,
        root_wind_min,
        crown_wind_max,
        atlas_alpha_coverage: atlas.alpha_coverage,
    };

    Ok(FoliageAsset {
        species: params.species,
        mesh: lod0,
        lod1_mesh: lod1,
        impostor_mesh,
        materials,
        embedded_textures,
        atlas,
        impostor_albedo_png,
        stats,
    })
}
