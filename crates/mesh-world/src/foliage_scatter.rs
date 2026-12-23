//! Deterministic biome foliage scatter engine with Halton quasi-random sampling,
//! spatial Poisson-disk minimum spacing, slope/elevation filtering, and road/building
//! exclusion zones.
//!
//! Pure-Rust `#![forbid(unsafe_code)]`, `wasm32-unknown-unknown`-compatible, and
//! strictly deterministic (`BTreeMap` iteration only, zero external crates).

use mesh_model::{ModelError, game::FoliageSpecies};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[inline]
fn invalid(msg: impl Into<String>) -> ModelError {
    ModelError::Invalid(msg.into())
}

/// Spatial footprint excluded from foliage placement (roads, buildings, clearings).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum FoliageExclusionZone {
    /// Circular exclusion disc in world XY.
    Circle { center: [f32; 2], radius: f32 },
    /// Axis-aligned rectangular building/courtyard footprint in world XY.
    Rect { min_xy: [f32; 2], max_xy: [f32; 2] },
    /// Polyline road or river corridor with symmetric half-width clearance in world XY.
    PolylineCorridor {
        points: Vec<[f32; 2]>,
        half_width: f32,
    },
}

/// Configuration for one species layer inside [`FoliageScatterSpec`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FoliageBiomeLayer {
    pub name: String,
    pub species: FoliageSpecies,
    /// Minimum horizontal Poisson-disk separation in meters (`> 0.05`).
    #[serde(default = "default_min_spacing")]
    pub min_spacing: f32,
    /// Minimum allowed terrain elevation in meters.
    #[serde(default = "default_min_elevation")]
    pub min_elevation: f32,
    /// Maximum allowed terrain elevation in meters.
    #[serde(default = "default_max_elevation")]
    pub max_elevation: f32,
    /// Maximum allowed surface slope in degrees (`0.0..=89.0`).
    #[serde(default = "default_max_slope_deg")]
    pub max_slope_deg: f32,
    /// Uniform instance scale range `[min_scale, max_scale]`.
    #[serde(default = "default_scale_range")]
    pub scale_range: [f32; 2],
    /// Maximum number of instances to place in this layer.
    pub max_instances: usize,
    /// Deterministic seed salt for this layer.
    #[serde(default)]
    pub seed_offset: u64,
}

fn default_min_spacing() -> f32 {
    2.5
}
fn default_min_elevation() -> f32 {
    -1_000.0
}
fn default_max_elevation() -> f32 {
    1_000.0
}
fn default_max_slope_deg() -> f32 {
    32.0
}
fn default_scale_range() -> [f32; 2] {
    [0.85, 1.20]
}

/// Complete declarative biome foliage scattering specification.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FoliageScatterSpec {
    pub min_xy: [f32; 2],
    pub max_xy: [f32; 2],
    pub seed: u64,
    pub layers: Vec<FoliageBiomeLayer>,
    #[serde(default)]
    pub exclusion_zones: Vec<FoliageExclusionZone>,
}

/// One placed foliage instance returned by [`scatter_foliage_instances`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct ScatteredFoliageInstance {
    pub name: String,
    pub layer: String,
    pub species: FoliageSpecies,
    pub position: [f32; 3],
    pub yaw_deg: f32,
    pub pitch_deg: f32,
    pub roll_deg: f32,
    pub scale: f32,
    pub variant_seed: u64,
    pub slope_deg: f32,
}

/// Placed instances and deterministic rejection telemetry from [`scatter_foliage_instances`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct FoliageScatterReport {
    pub instances: Vec<ScatteredFoliageInstance>,
    pub counts_by_layer: BTreeMap<String, usize>,
    pub rejected_by_exclusion: usize,
    pub rejected_by_slope: usize,
    pub rejected_by_elevation: usize,
    pub rejected_by_spacing: usize,
}

#[inline]
fn splitmix64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

#[inline]
fn unit_f64(x: u64) -> f64 {
    ((splitmix64(x) >> 11) as f64) / ((1u64 << 53) as f64)
}

/// Deterministic radical inverse (Halton sequence in arbitrary prime base).
#[inline]
fn halton(mut index: u64, base: u64) -> f64 {
    let mut f = 1.0f64;
    let mut r = 0.0f64;
    let base_f = base as f64;
    while index > 0 {
        f /= base_f;
        r += f * ((index % base) as f64);
        index /= base;
    }
    r
}

#[inline]
fn point_segment_dist_sq(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let abx = b[0] - a[0];
    let aby = b[1] - a[1];
    let apx = p[0] - a[0];
    let apy = p[1] - a[1];
    let len2 = abx * abx + aby * aby;
    let t = if len2 > 1e-12 {
        ((apx * abx + apy * aby) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let dx = apx - abx * t;
    let dy = apy - aby * t;
    dx * dx + dy * dy
}

/// Returns `true` when world XY point `xy` falls inside `zone`.
pub fn point_in_exclusion_zone(xy: [f32; 2], zone: &FoliageExclusionZone) -> bool {
    let px = f64::from(xy[0]);
    let py = f64::from(xy[1]);
    match zone {
        FoliageExclusionZone::Circle { center, radius } => {
            if !radius.is_finite() || *radius <= 0.0 {
                return false;
            }
            let dx = px - f64::from(center[0]);
            let dy = py - f64::from(center[1]);
            let r = f64::from(*radius);
            dx * dx + dy * dy <= r * r
        }
        FoliageExclusionZone::Rect { min_xy, max_xy } => {
            let x0 = f64::from(min_xy[0].min(max_xy[0]));
            let x1 = f64::from(min_xy[0].max(max_xy[0]));
            let y0 = f64::from(min_xy[1].min(max_xy[1]));
            let y1 = f64::from(min_xy[1].max(max_xy[1]));
            px >= x0 && px <= x1 && py >= y0 && py <= y1
        }
        FoliageExclusionZone::PolylineCorridor { points, half_width } => {
            if points.is_empty() || !half_width.is_finite() || *half_width <= 0.0 {
                return false;
            }
            let hw2 = f64::from(*half_width).powi(2);
            if points.len() == 1 {
                let dx = px - f64::from(points[0][0]);
                let dy = py - f64::from(points[0][1]);
                return dx * dx + dy * dy <= hw2;
            }
            for seg in points.windows(2) {
                let a = [f64::from(seg[0][0]), f64::from(seg[0][1])];
                let b = [f64::from(seg[1][0]), f64::from(seg[1][1])];
                if point_segment_dist_sq([px, py], a, b) <= hw2 {
                    return true;
                }
            }
            false
        }
    }
}

fn validate_scatter_spec(spec: &FoliageScatterSpec) -> Result<(), ModelError> {
    if spec
        .min_xy
        .iter()
        .chain(spec.max_xy.iter())
        .any(|v| !v.is_finite())
        || spec.max_xy[0] <= spec.min_xy[0]
        || spec.max_xy[1] <= spec.min_xy[1]
    {
        return Err(invalid(
            "foliage scatter bounds require finite min_xy < max_xy",
        ));
    }
    for layer in &spec.layers {
        if layer.name.trim().is_empty() {
            return Err(invalid("foliage biome layer name must be non-empty"));
        }
        if !layer.min_spacing.is_finite() || layer.min_spacing <= 0.05 {
            return Err(invalid(format!(
                "layer {:?} min_spacing must be finite > 0.05",
                layer.name
            )));
        }
        if !layer.min_elevation.is_finite()
            || !layer.max_elevation.is_finite()
            || layer.min_elevation > layer.max_elevation
        {
            return Err(invalid(format!(
                "layer {:?} elevation range invalid",
                layer.name
            )));
        }
        if !layer.max_slope_deg.is_finite() || !(0.0..=89.0).contains(&layer.max_slope_deg) {
            return Err(invalid(format!(
                "layer {:?} max_slope_deg must be in 0.0..=89.0",
                layer.name
            )));
        }
        if !layer.scale_range[0].is_finite()
            || !layer.scale_range[1].is_finite()
            || layer.scale_range[0] <= 0.0
            || layer.scale_range[0] > layer.scale_range[1]
        {
            return Err(invalid(format!(
                "layer {:?} scale_range must satisfy 0 < min <= max",
                layer.name
            )));
        }
    }
    Ok(())
}

/// Deterministically scatter biome foliage instances across `spec.min_xy..spec.max_xy`
/// using Halton (bases 2, 3) quasi-random sampling with spatial-grid Poisson-disk spacing,
/// elevation/slope filtering, and road/building exclusion zones.
///
/// `sample_terrain(x, y)` returns `(elevation_z, surface_normal)` in world coordinates (`+Z` up).
pub fn scatter_foliage_instances<F>(
    spec: &FoliageScatterSpec,
    sample_terrain: F,
) -> Result<FoliageScatterReport, ModelError>
where
    F: Fn(f32, f32) -> (f32, [f32; 3]),
{
    validate_scatter_spec(spec)?;

    let span_x = f64::from(spec.max_xy[0] - spec.min_xy[0]);
    let span_y = f64::from(spec.max_xy[1] - spec.min_xy[1]);

    let mut instances = Vec::new();
    let mut counts_by_layer = BTreeMap::new();
    let mut rejected_by_exclusion = 0usize;
    let mut rejected_by_slope = 0usize;
    let mut rejected_by_elevation = 0usize;
    let mut rejected_by_spacing = 0usize;

    // Cross-layer spatial collision registry so big trees don't overlap each other.
    // Small groundcover (`GrassClump`) only enforces its own layer spacing against other grass.
    let mut placed_woody: Vec<([f64; 2], f64)> = Vec::new();

    for (layer_idx, layer) in spec.layers.iter().enumerate() {
        let layer_seed = splitmix64(
            spec.seed
                ^ layer.seed_offset
                ^ ((layer_idx as u64 + 1).wrapping_mul(0xD1B5_4A32_D192_ED03)),
        );
        let jitter_x = unit_f64(layer_seed ^ 0x1111);
        let jitter_y = unit_f64(layer_seed ^ 0x2222);

        let cell_size = f64::from(layer.min_spacing).max(0.05);
        let min_dist_sq = cell_size * cell_size;
        let mut grid: BTreeMap<(i64, i64), Vec<[f64; 2]>> = BTreeMap::new();
        let mut placed_count = 0usize;

        let max_candidates = layer.max_instances.saturating_mul(24).clamp(64, 65_536);
        let is_woody = layer.species != FoliageSpecies::GrassClump;

        for attempt in 0..max_candidates {
            if placed_count >= layer.max_instances {
                break;
            }
            let seq_idx = (attempt as u64) + 1;
            let u = (halton(seq_idx, 2) + jitter_x).fract();
            let v = (halton(seq_idx, 3) + jitter_y).fract();
            let x = f64::from(spec.min_xy[0]) + u * span_x;
            let y = f64::from(spec.min_xy[1]) + v * span_y;
            let xy_f32 = [x as f32, y as f32];

            if spec
                .exclusion_zones
                .iter()
                .any(|zone| point_in_exclusion_zone(xy_f32, zone))
            {
                rejected_by_exclusion += 1;
                continue;
            }

            let (z, normal) = sample_terrain(xy_f32[0], xy_f32[1]);
            if !z.is_finite() || z < layer.min_elevation || z > layer.max_elevation {
                rejected_by_elevation += 1;
                continue;
            }

            let n_len = (f64::from(normal[0]).powi(2)
                + f64::from(normal[1]).powi(2)
                + f64::from(normal[2]).powi(2))
            .sqrt();
            let nz = if n_len > 1e-9 {
                (f64::from(normal[2]) / n_len).clamp(-1.0, 1.0)
            } else {
                1.0
            };
            let slope_deg = nz.acos().to_degrees() as f32;
            if slope_deg > layer.max_slope_deg {
                rejected_by_slope += 1;
                continue;
            }

            // Spatial-grid Poisson-disk check within this layer.
            let gx = (x / cell_size).floor() as i64;
            let gy = (y / cell_size).floor() as i64;
            let mut too_close = false;
            'grid_check: for dy in -1..=1 {
                for dx in -1..=1 {
                    if let Some(bucket) = grid.get(&(gx + dx, gy + dy)) {
                        for other in bucket {
                            let ddx = other[0] - x;
                            let ddy = other[1] - y;
                            if ddx * ddx + ddy * ddy < min_dist_sq {
                                too_close = true;
                                break 'grid_check;
                            }
                        }
                    }
                }
            }

            // Also avoid placing woody plants inside an already-placed trunk radius.
            if !too_close && is_woody {
                let half_clear = cell_size * 0.45;
                for &(other_xy, other_clear) in &placed_woody {
                    let min_sep = half_clear.min(other_clear);
                    let ddx = other_xy[0] - x;
                    let ddy = other_xy[1] - y;
                    if ddx * ddx + ddy * ddy < min_sep * min_sep {
                        too_close = true;
                        break;
                    }
                }
            }

            if too_close {
                rejected_by_spacing += 1;
                continue;
            }

            grid.entry((gx, gy)).or_default().push([x, y]);
            if is_woody {
                placed_woody.push(([x, y], cell_size * 0.45));
            }

            let h_seed = splitmix64(layer_seed ^ seq_idx.wrapping_mul(0x9E37_79B9_7F4A_7C15));
            let yaw_deg = (unit_f64(h_seed ^ 0xA1) * 360.0) as f32;
            let pitch_deg = ((unit_f64(h_seed ^ 0xB2) - 0.5) * 6.0) as f32;
            let roll_deg = ((unit_f64(h_seed ^ 0xC3) - 0.5) * 6.0) as f32;
            let s_t = unit_f64(h_seed ^ 0xD4) as f32;
            let scale = layer.scale_range[0] + s_t * (layer.scale_range[1] - layer.scale_range[0]);

            instances.push(ScatteredFoliageInstance {
                name: format!("{}_{placed_count}", layer.name),
                layer: layer.name.clone(),
                species: layer.species,
                position: [xy_f32[0], xy_f32[1], z],
                yaw_deg,
                pitch_deg,
                roll_deg,
                scale,
                variant_seed: h_seed,
                slope_deg,
            });
            placed_count += 1;
        }

        counts_by_layer.insert(layer.name.clone(), placed_count);
    }

    Ok(FoliageScatterReport {
        instances,
        counts_by_layer,
        rejected_by_exclusion,
        rejected_by_slope,
        rejected_by_elevation,
        rejected_by_spacing,
    })
}
