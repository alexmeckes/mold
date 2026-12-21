//! Instanced scene graphs, deterministic Bridson Poisson-disk surface scatter,
//! and deduplicated glTF 2.0 `.glb` scene export/verification.

use crate::game::export::{AlphaMode, Material};
use crate::spatial::SpatialIndex;
use crate::{
    FaceId, ModelError, PolyMesh, cross, dot, invalid, shading, sub, triangulate, unsupported,
    validate,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

pub const MAX_SCENE_ASSETS: usize = 64;
pub const MAX_SCENE_INSTANCES: usize = 4096;

const MAX_SCATTER_INSTANCES: usize = 2048;
const BRIDSON_CANDIDATES: usize = 24;
const MAX_SEED_ATTEMPTS: usize = 256;
const MAX_NAME_CHARS: usize = 256;
const GLB_MAGIC: u32 = 0x4654_6c67;
const GLB_CHUNK_JSON: u32 = 0x4e4f_534a;
const GLB_CHUNK_BIN: u32 = 0x004e_4942;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ExclusionZone {
    Circle { center: [f32; 2], radius: f32 },
    Box { min: [f32; 2], max: [f32; 2] },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct ScatterOptions {
    pub seed: u64,
    pub min_spacing: f32,
    pub max_instances: usize,
    pub region: Option<([f32; 2], [f32; 2])>,
    pub min_height: Option<f32>,
    pub max_height: Option<f32>,
    pub max_slope_deg: f32,
    pub align_to_normal: f32,
    pub yaw_range_deg: [f32; 2],
    pub scale_range: [f32; 2],
    pub sink_offset: f32,
    pub exclusion_zones: Vec<ExclusionZone>,
}

impl Default for ScatterOptions {
    fn default() -> Self {
        Self {
            seed: 42,
            min_spacing: 2.0,
            max_instances: 64,
            region: None,
            min_height: None,
            max_height: None,
            max_slope_deg: 35.0,
            align_to_normal: 0.25,
            yaw_range_deg: [0.0, 360.0],
            scale_range: [0.85, 1.15],
            sink_offset: 0.0,
            exclusion_zones: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct SceneInstance {
    pub name: String,
    pub asset: String,
    pub layer: String,
    pub translation: [f32; 3],
    pub rotation_quat: [f32; 4], // unit quaternion [x, y, z, w]
    pub scale: [f32; 3],
}

#[derive(Clone, Debug)]
pub struct SceneAsset {
    pub mesh: PolyMesh,
    pub materials: BTreeMap<u32, Material>,
}

#[derive(Clone, Debug, Default)]
pub struct SceneGraph {
    pub name: String,
    pub assets: BTreeMap<String, SceneAsset>,
    pub instances: Vec<SceneInstance>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct SceneGlbSummary {
    pub mesh_count: usize,
    pub node_count: usize,
    pub instance_node_count: usize,
    pub material_count: usize,
}

/// Deterministic SplitMix64 PRNG for reproducible scene scatter.
struct SplitMix64 {
    state: u64,
}

impl SplitMix64 {
    fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// Uniform float in `[0.0, 1.0)`.
    fn next_f64(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 * (1.0 / (1u64 << 53) as f64)
    }

    fn next_range_f64(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (hi - lo) * self.next_f64()
    }
}

fn normalize_quat_f64(q: [f64; 4]) -> Result<[f64; 4], ModelError> {
    if q.iter().any(|v| !v.is_finite()) {
        return Err(invalid("quaternion components must be finite"));
    }
    let norm = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]).sqrt();
    if !norm.is_finite() || norm <= 1e-12 {
        return Err(invalid("quaternion must be nonzero"));
    }
    Ok([q[0] / norm, q[1] / norm, q[2] / norm, q[3] / norm])
}

fn quat_mul_f64(a: [f64; 4], b: [f64; 4]) -> [f64; 4] {
    let [ax, ay, az, aw] = a;
    let [bx, by, bz, bw] = b;
    [
        aw * bx + ax * bw + ay * bz - az * by,
        aw * by - ax * bz + ay * bw + az * bx,
        aw * bz + ax * by - ay * bx + az * bw,
        aw * bw - ax * bx - ay * by - az * bz,
    ]
}

/// Convert XYZ Euler angles in degrees (`Rz * Ry * Rx`) to a normalized `[x, y, z, w]` quaternion.
pub fn quat_from_euler_deg(rotation_deg: [f64; 3]) -> [f32; 4] {
    if rotation_deg.iter().any(|v| !v.is_finite()) {
        return [0.0, 0.0, 0.0, 1.0];
    }
    let (sx, cx) = (0.5 * rotation_deg[0].to_radians()).sin_cos();
    let (sy, cy) = (0.5 * rotation_deg[1].to_radians()).sin_cos();
    let (sz, cz) = (0.5 * rotation_deg[2].to_radians()).sin_cos();

    let raw = [
        cz * cy * sx - sz * sy * cx,
        cz * sy * cx + sz * cy * sx,
        sz * cy * cx - cz * sy * sx,
        cz * cy * cx + sz * sy * sx,
    ];
    match normalize_quat_f64(raw) {
        Ok(q) => [q[0] as f32, q[1] as f32, q[2] as f32, q[3] as f32],
        Err(_) => [0.0, 0.0, 0.0, 1.0],
    }
}

fn quat_to_matrix_f64(t: [f32; 3], q: [f32; 4], s: [f32; 3]) -> [f64; 16] {
    let [x, y, z, w] = normalize_quat_f64(q.map(f64::from)).unwrap_or([0.0, 0.0, 0.0, 1.0]);
    let [sx, sy, sz] = s.map(f64::from);
    let [tx, ty, tz] = t.map(f64::from);

    let r00 = 1.0 - 2.0 * (y * y + z * z);
    let r01 = 2.0 * (x * y - z * w);
    let r02 = 2.0 * (x * z + y * w);

    let r10 = 2.0 * (x * y + z * w);
    let r11 = 1.0 - 2.0 * (x * x + z * z);
    let r12 = 2.0 * (y * z - x * w);

    let r20 = 2.0 * (x * z - y * w);
    let r21 = 2.0 * (y * z + x * w);
    let r22 = 1.0 - 2.0 * (x * x + y * y);

    [
        r00 * sx,
        r10 * sx,
        r20 * sx,
        0.0,
        r01 * sy,
        r11 * sy,
        r21 * sy,
        0.0,
        r02 * sz,
        r12 * sz,
        r22 * sz,
        0.0,
        tx,
        ty,
        tz,
        1.0,
    ]
}

/// Build a column-major 4×4 TRS matrix (`T * R * S`).
pub fn quat_to_matrix_col_major(t: [f32; 3], q: [f32; 4], s: [f32; 3]) -> [f32; 16] {
    quat_to_matrix_f64(t, q, s).map(|v| v as f32)
}

fn triangle_upward_normal(
    p0: [f32; 3],
    p1: [f32; 3],
    p2: [f32; 3],
) -> Result<[f32; 3], ModelError> {
    let n = cross(sub(p1, p0), sub(p2, p0));
    let len = dot(n, n).sqrt();
    if !len.is_finite() || len <= 1e-20 {
        return Err(invalid("degenerate hit triangle normal"));
    }
    let mut u = [n[0] / len, n[1] / len, n[2] / len];
    if u[2] < 0.0 {
        u = [-u[0], -u[1], -u[2]];
    }
    Ok([u[0] as f32, u[1] as f32, u[2] as f32])
}

fn mesh_aabb_f64(mesh: &PolyMesh) -> Result<([f64; 3], [f64; 3]), ModelError> {
    if mesh.vertices.is_empty() {
        return Err(invalid("mesh has no vertices"));
    }
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for p in mesh.vertices.values() {
        for k in 0..3 {
            let v = f64::from(p[k]);
            if !v.is_finite() {
                return Err(invalid("mesh vertex coordinate must be finite"));
            }
            lo[k] = lo[k].min(v);
            hi[k] = hi[k].max(v);
        }
    }
    Ok((lo, hi))
}

/// Cast a downward vertical ray onto `surface` at `xy` and return `(hit_z, upward_unit_normal)`.
pub fn sample_surface_height(
    surface: &PolyMesh,
    xy: [f32; 2],
) -> Result<Option<(f32, [f32; 3])>, ModelError> {
    if !xy[0].is_finite() || !xy[1].is_finite() {
        return Err(invalid("sample xy coordinates must be finite"));
    }
    let index = SpatialIndex::new(surface)?;
    if surface.vertices.is_empty() || surface.faces.is_empty() {
        return Ok(None);
    }
    let (_, hi) = mesh_aabb_f64(surface)?;
    let origin = [f64::from(xy[0]), f64::from(xy[1]), hi[2] + 10.0];
    let Some(hit) = index.ray_cast(origin, [0.0, 0.0, -1.0])? else {
        return Ok(None);
    };

    let normal = if let Some(face) = surface.faces.get(&hit.face)
        && face.vertices.len() == 3
        && face.hole_starts.is_empty()
    {
        triangle_upward_normal(
            surface.vertices[&face.vertices[0]],
            surface.vertices[&face.vertices[1]],
            surface.vertices[&face.vertices[2]],
        )?
    } else {
        let tri = triangulate(surface)?;
        let indices = tri
            .mesh
            .triangles
            .get(hit.triangle)
            .ok_or_else(|| invalid("hit triangle index out of bounds"))?;
        triangle_upward_normal(
            tri.mesh.positions[indices[0] as usize],
            tri.mesh.positions[indices[1] as usize],
            tri.mesh.positions[indices[2] as usize],
        )?
    };
    Ok(Some((hit.point[2] as f32, normal)))
}

fn validate_label(label: &str, kind: &str, allow_empty: bool) -> Result<(), ModelError> {
    if (!allow_empty && label.is_empty())
        || label.chars().count() > MAX_NAME_CHARS
        || label.chars().any(char::is_control)
    {
        return Err(invalid(format!(
            "{kind} must be bounded (<= {MAX_NAME_CHARS} chars) and contain no control characters"
        )));
    }
    Ok(())
}

fn validate_scatter_options(options: &ScatterOptions) -> Result<(), ModelError> {
    if !options.min_spacing.is_finite() || options.min_spacing <= 0.0 {
        return Err(invalid("min_spacing must be finite and > 0"));
    }
    if !(1..=MAX_SCATTER_INSTANCES).contains(&options.max_instances) {
        return Err(invalid(format!(
            "max_instances must be in 1..={MAX_SCATTER_INSTANCES}"
        )));
    }
    if !options.max_slope_deg.is_finite() || !(0.0..=90.0).contains(&options.max_slope_deg) {
        return Err(invalid("max_slope_deg must be finite and in 0..=90"));
    }
    if !options.align_to_normal.is_finite() || !(0.0..=1.0).contains(&options.align_to_normal) {
        return Err(invalid("align_to_normal must be finite and in 0..=1"));
    }
    if !options.yaw_range_deg[0].is_finite()
        || !options.yaw_range_deg[1].is_finite()
        || options.yaw_range_deg[0] > options.yaw_range_deg[1]
    {
        return Err(invalid(
            "yaw_range_deg must be finite with yaw_range_deg[0] <= yaw_range_deg[1]",
        ));
    }
    if !options.scale_range[0].is_finite()
        || !options.scale_range[1].is_finite()
        || options.scale_range[0] <= 0.0
        || options.scale_range[0] > options.scale_range[1]
    {
        return Err(invalid(
            "scale_range must be finite with 0 < scale_range[0] <= scale_range[1]",
        ));
    }
    if !options.sink_offset.is_finite() {
        return Err(invalid("sink_offset must be finite"));
    }
    if let Some(lo) = options.min_height
        && !lo.is_finite()
    {
        return Err(invalid("min_height must be finite"));
    }
    if let Some(hi) = options.max_height
        && !hi.is_finite()
    {
        return Err(invalid("max_height must be finite"));
    }
    if let (Some(lo), Some(hi)) = (options.min_height, options.max_height)
        && lo > hi
    {
        return Err(invalid("min_height must be <= max_height"));
    }
    if let Some((min_xy, max_xy)) = options.region
        && (!min_xy[0].is_finite()
            || !min_xy[1].is_finite()
            || !max_xy[0].is_finite()
            || !max_xy[1].is_finite()
            || min_xy[0] >= max_xy[0]
            || min_xy[1] >= max_xy[1])
    {
        return Err(invalid("scatter region must be finite with min < max"));
    }
    for zone in &options.exclusion_zones {
        match zone {
            ExclusionZone::Circle { center, radius } => {
                if !center[0].is_finite()
                    || !center[1].is_finite()
                    || !radius.is_finite()
                    || *radius <= 0.0
                {
                    return Err(invalid(
                        "circle exclusion zone requires finite center and radius > 0",
                    ));
                }
            }
            ExclusionZone::Box { min, max } => {
                if !min[0].is_finite()
                    || !min[1].is_finite()
                    || !max[0].is_finite()
                    || !max[1].is_finite()
                    || min[0] >= max[0]
                    || min[1] >= max[1]
                {
                    return Err(invalid(
                        "box exclusion zone requires finite min < max bounds",
                    ));
                }
            }
        }
    }
    Ok(())
}

fn is_excluded(xy: [f32; 2], zones: &[ExclusionZone]) -> bool {
    let x = f64::from(xy[0]);
    let y = f64::from(xy[1]);
    zones.iter().any(|zone| match zone {
        ExclusionZone::Circle { center, radius } => {
            let dx = x - f64::from(center[0]);
            let dy = y - f64::from(center[1]);
            let r = f64::from(*radius);
            dx * dx + dy * dy <= r * r
        }
        ExclusionZone::Box { min, max } => {
            (min[0]..=max[0]).contains(&xy[0]) && (min[1]..=max[1]).contains(&xy[1])
        }
    })
}

fn blended_orientation(normal: [f32; 3], align_to_normal: f64, yaw_deg: f64) -> [f32; 4] {
    let nx = f64::from(normal[0]);
    let ny = f64::from(normal[1]);
    let nz = f64::from(normal[2]).clamp(-1.0, 1.0);

    // Shortest-arc rotation from +Z = (0, 0, 1) to `normal` has axis (-ny, nx, 0).
    let sin_theta = (-ny).hypot(nx);
    let theta = sin_theta.atan2(nz);
    let tilt_angle = theta * align_to_normal;

    let q_tilt = if sin_theta <= 1e-12 || tilt_angle <= 1e-12 {
        [0.0, 0.0, 0.0, 1.0]
    } else {
        let ax = -ny / sin_theta;
        let ay = nx / sin_theta;
        let (s, c) = (0.5 * tilt_angle).sin_cos();
        [ax * s, ay * s, 0.0, c]
    };

    let (sy, cy) = (0.5 * yaw_deg.to_radians()).sin_cos();
    let q_yaw = [0.0, 0.0, sy, cy];

    let composed = quat_mul_f64(q_tilt, q_yaw);
    match normalize_quat_f64(composed) {
        Ok(q) => [q[0] as f32, q[1] as f32, q[2] as f32, q[3] as f32],
        Err(_) => [0.0, 0.0, 0.0, 1.0],
    }
}

struct ScatterContext<'a> {
    index: &'a SpatialIndex,
    positions: &'a [[f32; 3]],
    triangles: &'a [[u32; 3]],
    asset_name: &'a str,
    layer_name: &'a str,
    options: &'a ScatterOptions,
    region_min: [f64; 2],
    region_max: [f64; 2],
    ray_start_z: f64,
    min_spacing_sq: f64,
    cell_size: f64,
}

struct ScatterState {
    grid: BTreeMap<(i64, i64), usize>,
    placed_xy: Vec<[f32; 2]>,
    instances: Vec<SceneInstance>,
}

impl ScatterContext<'_> {
    fn grid_cell(&self, xy: [f32; 2]) -> (i64, i64) {
        let gx = ((f64::from(xy[0]) - self.region_min[0]) / self.cell_size).floor() as i64;
        let gy = ((f64::from(xy[1]) - self.region_min[1]) / self.cell_size).floor() as i64;
        (gx, gy)
    }

    fn try_place(
        &self,
        cx: f64,
        cy: f64,
        rng: &mut SplitMix64,
        state: &mut ScatterState,
    ) -> Result<Option<usize>, ModelError> {
        let xy = [cx as f32, cy as f32];
        let xf = f64::from(xy[0]);
        let yf = f64::from(xy[1]);
        if !xf.is_finite()
            || !yf.is_finite()
            || !(self.region_min[0]..=self.region_max[0]).contains(&xf)
            || !(self.region_min[1]..=self.region_max[1]).contains(&yf)
        {
            return Ok(None);
        }
        if is_excluded(xy, &self.options.exclusion_zones) {
            return Ok(None);
        }

        let (gx, gy) = self.grid_cell(xy);
        for dy in -2..=2 {
            for dx in -2..=2 {
                if let Some(&other_idx) = state.grid.get(&(gx + dx, gy + dy)) {
                    let other = state.placed_xy[other_idx];
                    let ddx = xf - f64::from(other[0]);
                    let ddy = yf - f64::from(other[1]);
                    if ddx * ddx + ddy * ddy < self.min_spacing_sq {
                        return Ok(None);
                    }
                }
            }
        }

        let Some(hit) = self
            .index
            .ray_cast([xf, yf, self.ray_start_z], [0.0, 0.0, -1.0])?
        else {
            return Ok(None);
        };
        let hit_z = hit.point[2] as f32;
        if !hit_z.is_finite() {
            return Ok(None);
        }
        if let Some(lo) = self.options.min_height
            && hit_z < lo
        {
            return Ok(None);
        }
        if let Some(hi) = self.options.max_height
            && hit_z > hi
        {
            return Ok(None);
        }

        let tri_idx = self
            .triangles
            .get(hit.triangle)
            .ok_or_else(|| invalid("hit triangle index out of bounds"))?;
        let normal = triangle_upward_normal(
            self.positions[tri_idx[0] as usize],
            self.positions[tri_idx[1] as usize],
            self.positions[tri_idx[2] as usize],
        )?;
        let slope_deg = f64::from(normal[2]).clamp(-1.0, 1.0).acos().to_degrees();
        if slope_deg > f64::from(self.options.max_slope_deg) {
            return Ok(None);
        }

        let yaw_deg = rng.next_range_f64(
            f64::from(self.options.yaw_range_deg[0]),
            f64::from(self.options.yaw_range_deg[1]),
        );
        let scale_s = rng.next_range_f64(
            f64::from(self.options.scale_range[0]),
            f64::from(self.options.scale_range[1]),
        ) as f32;
        let rotation_quat =
            blended_orientation(normal, f64::from(self.options.align_to_normal), yaw_deg);

        let idx = state.instances.len();
        state.instances.push(SceneInstance {
            name: format!("{}_{idx}", self.layer_name),
            asset: self.asset_name.to_owned(),
            layer: self.layer_name.to_owned(),
            translation: [xy[0], xy[1], hit_z - self.options.sink_offset],
            rotation_quat,
            scale: [scale_s, scale_s, scale_s],
        });
        state.placed_xy.push(xy);
        state.grid.insert((gx, gy), idx);
        Ok(Some(idx))
    }
}

/// Deterministically scatter asset instances onto `surface` via Bridson Poisson-disk sampling.
pub fn scatter_on_surface(
    surface: &PolyMesh,
    asset_name: &str,
    layer_name: &str,
    options: &ScatterOptions,
) -> Result<Vec<SceneInstance>, ModelError> {
    validate_label(asset_name, "asset_name", false)?;
    validate_label(layer_name, "layer_name", false)?;
    if layer_name.chars().count() > 128 {
        return Err(invalid("layer_name must be <= 128 chars"));
    }
    validate_scatter_options(options)?;
    if surface.vertices.is_empty() || surface.faces.is_empty() {
        return Err(invalid("scatter surface must not be empty"));
    }

    let index = SpatialIndex::new(surface)?;
    let derived = triangulate(surface)?;
    let (surf_min, surf_max) = mesh_aabb_f64(surface)?;

    let (region_min, region_max) = match options.region {
        Some((lo, hi)) => (
            [f64::from(lo[0]), f64::from(lo[1])],
            [f64::from(hi[0]), f64::from(hi[1])],
        ),
        None => ([surf_min[0], surf_min[1]], [surf_max[0], surf_max[1]]),
    };
    let width = region_max[0] - region_min[0];
    let height = region_max[1] - region_min[1];
    if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
        return Err(invalid("scatter region must have positive XY area"));
    }

    let min_spacing = f64::from(options.min_spacing);
    // Slightly smaller than r / sqrt(2) so a cell diagonal is strictly < min_spacing,
    // guaranteeing at most one accepted sample per cell while keeping 5x5 checks exact.
    let cell_size = (min_spacing / std::f64::consts::SQRT_2) * 0.999;

    let ctx = ScatterContext {
        index: &index,
        positions: &derived.mesh.positions,
        triangles: &derived.mesh.triangles,
        asset_name,
        layer_name,
        options,
        region_min,
        region_max,
        ray_start_z: surf_max[2] + 10.0,
        min_spacing_sq: min_spacing * min_spacing,
        cell_size,
    };

    let mut rng = SplitMix64::new(options.seed);
    let mut state = ScatterState {
        grid: BTreeMap::new(),
        placed_xy: Vec::with_capacity(options.max_instances),
        instances: Vec::with_capacity(options.max_instances),
    };
    let mut active = Vec::new();

    for _ in 0..MAX_SEED_ATTEMPTS {
        if state.instances.len() >= options.max_instances {
            break;
        }
        let sx = rng.next_range_f64(region_min[0], region_max[0]);
        let sy = rng.next_range_f64(region_min[1], region_max[1]);
        let Some(seed_idx) = ctx.try_place(sx, sy, &mut rng, &mut state)? else {
            continue;
        };
        active.push(seed_idx);

        while !active.is_empty() && state.instances.len() < options.max_instances {
            let pick = (rng.next_u64() as usize) % active.len();
            let base = state.placed_xy[active[pick]];
            let mut found = false;
            for _ in 0..BRIDSON_CANDIDATES {
                let angle = rng.next_range_f64(0.0, std::f64::consts::TAU);
                let radius = min_spacing * (1.0 + 3.0 * rng.next_f64()).sqrt();
                let cx = f64::from(base[0]) + radius * angle.cos();
                let cy = f64::from(base[1]) + radius * angle.sin();
                if let Some(new_idx) = ctx.try_place(cx, cy, &mut rng, &mut state)? {
                    active.push(new_idx);
                    found = true;
                    break;
                }
            }
            if !found {
                active.swap_remove(pick);
            }
        }
    }

    Ok(state.instances)
}

fn validate_instance_transform(inst: &SceneInstance) -> Result<[f64; 4], ModelError> {
    if inst.translation.iter().any(|v| !v.is_finite()) {
        return Err(invalid(format!(
            "instance '{}' has non-finite translation",
            inst.name
        )));
    }
    if inst.scale.iter().any(|v| !v.is_finite() || *v <= 0.0) {
        return Err(invalid(format!(
            "instance '{}' scale must be finite and > 0",
            inst.name
        )));
    }
    normalize_quat_f64(inst.rotation_quat.map(f64::from)).map_err(|_| {
        invalid(format!(
            "instance '{}' rotation_quat must be finite and nonzero",
            inst.name
        ))
    })
}

/// Compute tight world-space AABB `([min; 3], [max; 3])` across all instances in `graph`.
pub fn scene_bounds(graph: &SceneGraph) -> Result<([f32; 3], [f32; 3]), ModelError> {
    if graph.instances.is_empty() {
        return Err(invalid("scene must contain at least one instance"));
    }

    let mut local_bounds = BTreeMap::<&str, ([f64; 3], [f64; 3])>::new();
    let mut world_min = [f64::INFINITY; 3];
    let mut world_max = [f64::NEG_INFINITY; 3];

    for inst in &graph.instances {
        validate_instance_transform(inst)?;
        let (lo, hi) = if let Some(&cached) = local_bounds.get(inst.asset.as_str()) {
            cached
        } else {
            let asset = graph.assets.get(&inst.asset).ok_or_else(|| {
                invalid(format!(
                    "instance '{}' references unknown asset '{}'",
                    inst.name, inst.asset
                ))
            })?;
            let bounds = mesh_aabb_f64(&asset.mesh)?;
            local_bounds.insert(inst.asset.as_str(), bounds);
            bounds
        };

        let m = quat_to_matrix_f64(inst.translation, inst.rotation_quat, inst.scale);
        for lx in [lo[0], hi[0]] {
            for ly in [lo[1], hi[1]] {
                for lz in [lo[2], hi[2]] {
                    let wx = m[0] * lx + m[4] * ly + m[8] * lz + m[12];
                    let wy = m[1] * lx + m[5] * ly + m[9] * lz + m[13];
                    let wz = m[2] * lx + m[6] * ly + m[10] * lz + m[14];
                    if !wx.is_finite() || !wy.is_finite() || !wz.is_finite() {
                        return Err(invalid("transformed scene bounds overflowed"));
                    }
                    world_min[0] = world_min[0].min(wx);
                    world_min[1] = world_min[1].min(wy);
                    world_min[2] = world_min[2].min(wz);
                    world_max[0] = world_max[0].max(wx);
                    world_max[1] = world_max[1].max(wy);
                    world_max[2] = world_max[2].max(wz);
                }
            }
        }
    }

    let min_f32 = world_min.map(|v| v as f32);
    let max_f32 = world_max.map(|v| v as f32);
    if min_f32.iter().chain(max_f32.iter()).any(|v| !v.is_finite()) {
        return Err(invalid("scene bounds exceed f32 range"));
    }
    Ok((min_f32, max_f32))
}

fn canonical_f32_bits(v: f32) -> u32 {
    if v == 0.0 { 0 } else { v.to_bits() }
}

fn validate_material(mat: &Material) -> Result<(), ModelError> {
    if mat
        .base_color
        .iter()
        .any(|c| !c.is_finite() || !(0.0..=1.0).contains(c))
    {
        return Err(invalid("material base_color must be finite in 0..=1"));
    }
    if !mat.metallic.is_finite() || !(0.0..=1.0).contains(&mat.metallic) {
        return Err(invalid("material metallic must be finite in 0..=1"));
    }
    if !mat.roughness.is_finite() || !(0.0..=1.0).contains(&mat.roughness) {
        return Err(invalid("material roughness must be finite in 0..=1"));
    }
    if !mat.alpha_cutoff.is_finite() || mat.alpha_cutoff < 0.0 {
        return Err(invalid("material alpha_cutoff must be finite and >= 0"));
    }
    if mat
        .emissive_factor
        .iter()
        .any(|c| !c.is_finite() || !(0.0..=1.0).contains(c))
    {
        return Err(invalid("material emissive_factor must be finite in 0..=1"));
    }
    if mat
        .emissive_strength
        .is_some_and(|s| !s.is_finite() || s < 0.0)
    {
        return Err(invalid(
            "material emissive_strength must be finite and >= 0",
        ));
    }
    if let Some(tf) = mat.uv_transform
        && (!tf.offset[0].is_finite()
            || !tf.offset[1].is_finite()
            || !tf.rotation.is_finite()
            || !tf.scale[0].is_finite()
            || !tf.scale[1].is_finite())
    {
        return Err(invalid("material uv_transform values must be finite"));
    }
    if let Some(cc) = mat.clearcoat
        && (!cc.factor.is_finite()
            || !(0.0..=1.0).contains(&cc.factor)
            || !cc.roughness.is_finite()
            || !(0.0..=1.0).contains(&cc.roughness))
    {
        return Err(invalid(
            "material clearcoat factor and roughness must be finite in 0..=1",
        ));
    }
    if mat
        .transmission_factor
        .is_some_and(|t| !t.is_finite() || !(0.0..=1.0).contains(&t))
    {
        return Err(invalid(
            "material transmission_factor must be finite in 0..=1",
        ));
    }
    if mat
        .ior
        .is_some_and(|ior| !ior.is_finite() || (ior != 0.0 && ior < 1.0))
    {
        return Err(invalid("material ior must be finite and >= 1.0 (or 0.0)"));
    }
    if let Some(name) = &mat.name {
        validate_label(name, "material name", false)?;
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct MaterialKey {
    name: String,
    base_color: [u32; 4],
    metallic: u32,
    roughness: u32,
    double_sided: bool,
    alpha_mode: u8,
    alpha_cutoff: u32,
    emissive_factor: [u32; 3],
    emissive_strength: Option<u32>,
    clearcoat: Option<[u32; 2]>,
    transmission_factor: Option<u32>,
    ior: Option<u32>,
}

#[derive(Default)]
struct SceneGlbBuilder {
    data: Vec<u8>,
    views: Vec<Value>,
    accessors: Vec<Value>,
    materials: Vec<Value>,
    material_cache: BTreeMap<MaterialKey, usize>,
    meshes: Vec<Value>,
    extensions_used: BTreeSet<&'static str>,
}

impl SceneGlbBuilder {
    fn intern_material(&mut self, mat_id: u32, mat: &Material) -> usize {
        let name = mat
            .name
            .clone()
            .unwrap_or_else(|| format!("material_{mat_id}"));
        let resolved_alpha = mat.alpha_mode.clone().unwrap_or_else(|| {
            if mat.base_color[3] < 1.0 {
                AlphaMode::Blend
            } else {
                AlphaMode::Opaque
            }
        });
        let alpha_code = match resolved_alpha {
            AlphaMode::Opaque => 0,
            AlphaMode::Mask => 1,
            AlphaMode::Blend => 2,
        };
        let key = MaterialKey {
            name: name.clone(),
            base_color: mat.base_color.map(canonical_f32_bits),
            metallic: canonical_f32_bits(mat.metallic),
            roughness: canonical_f32_bits(mat.roughness),
            double_sided: mat.double_sided,
            alpha_mode: alpha_code,
            alpha_cutoff: if resolved_alpha == AlphaMode::Mask {
                canonical_f32_bits(mat.alpha_cutoff)
            } else {
                0
            },
            emissive_factor: mat.emissive_factor.map(canonical_f32_bits),
            emissive_strength: mat.emissive_strength.map(canonical_f32_bits),
            clearcoat: mat.clearcoat.map(|cc| {
                [
                    canonical_f32_bits(cc.factor),
                    canonical_f32_bits(cc.roughness),
                ]
            }),
            transmission_factor: mat.transmission_factor.map(canonical_f32_bits),
            ior: mat.ior.map(canonical_f32_bits),
        };
        if let Some(&existing) = self.material_cache.get(&key) {
            return existing;
        }

        let mut value = json!({
            "name": name,
            "pbrMetallicRoughness": {
                "baseColorFactor": mat.base_color,
                "metallicFactor": mat.metallic,
                "roughnessFactor": mat.roughness
            },
            "doubleSided": mat.double_sided,
            "alphaMode": resolved_alpha
        });
        if resolved_alpha == AlphaMode::Mask {
            value["alphaCutoff"] = json!(mat.alpha_cutoff);
        }
        if mat.emissive_factor.iter().any(|&c| c > 0.0) {
            value["emissiveFactor"] = json!(mat.emissive_factor);
        }
        let mut mat_extensions = serde_json::Map::new();
        if let Some(strength) = mat.emissive_strength {
            self.extensions_used
                .insert("KHR_materials_emissive_strength");
            mat_extensions.insert(
                "KHR_materials_emissive_strength".to_owned(),
                json!({ "emissiveStrength": strength }),
            );
        }
        if let Some(cc) = mat.clearcoat {
            self.extensions_used.insert("KHR_materials_clearcoat");
            mat_extensions.insert(
                "KHR_materials_clearcoat".to_owned(),
                json!({
                    "clearcoatFactor": cc.factor,
                    "clearcoatRoughnessFactor": cc.roughness
                }),
            );
        }
        if let Some(tf) = mat.transmission_factor {
            self.extensions_used.insert("KHR_materials_transmission");
            mat_extensions.insert(
                "KHR_materials_transmission".to_owned(),
                json!({ "transmissionFactor": tf }),
            );
        }
        if let Some(ior) = mat.ior {
            self.extensions_used.insert("KHR_materials_ior");
            mat_extensions.insert("KHR_materials_ior".to_owned(), json!({ "ior": ior }));
        }
        if !mat_extensions.is_empty() {
            value["extensions"] = Value::Object(mat_extensions);
        }

        let idx = self.materials.len();
        self.materials.push(value);
        self.material_cache.insert(key, idx);
        idx
    }

    fn push_instance_accessor(
        &mut self,
        byte_offset: usize,
        byte_length: usize,
        count: usize,
        kind: &str,
        bounds: Option<([f32; 3], [f32; 3])>,
    ) -> usize {
        let view = self.views.len();
        self.views.push(json!({
            "buffer": 0,
            "byteOffset": byte_offset,
            "byteLength": byte_length
        }));
        let id = self.accessors.len();
        let mut accessor = json!({
            "bufferView": view,
            "componentType": 5126,
            "count": count,
            "type": kind
        });
        if let Some((lo, hi)) = bounds {
            accessor["min"] = json!(lo);
            accessor["max"] = json!(hi);
        }
        self.accessors.push(accessor);
        id
    }

    fn write_gpu_instancing_attributes(
        &mut self,
        instances: &[(&SceneInstance, [f64; 4])],
    ) -> Value {
        while !self.data.len().is_multiple_of(4) {
            self.data.push(0);
        }
        let count = instances.len();
        let trans_len = count * 12;
        let rot_len = count * 16;
        let scale_len = count * 12;
        let base_offset = self.data.len();
        self.data
            .resize(base_offset + trans_len + rot_len + scale_len, 0);
        let (trans_bytes, rest) = self.data[base_offset..].split_at_mut(trans_len);
        let (rot_bytes, scale_bytes) = rest.split_at_mut(rot_len);

        let mut t_min = [f32::INFINITY; 3];
        let mut t_max = [f32::NEG_INFINITY; 3];
        for (i, (inst, unit_q)) in instances.iter().enumerate() {
            for j in 0..3 {
                t_min[j] = t_min[j].min(inst.translation[j]);
                t_max[j] = t_max[j].max(inst.translation[j]);
            }
            let o12 = i * 12;
            trans_bytes[o12..o12 + 4].copy_from_slice(&inst.translation[0].to_le_bytes());
            trans_bytes[o12 + 4..o12 + 8].copy_from_slice(&inst.translation[1].to_le_bytes());
            trans_bytes[o12 + 8..o12 + 12].copy_from_slice(&inst.translation[2].to_le_bytes());

            let q = unit_q.map(|c| c as f32);
            let o16 = i * 16;
            rot_bytes[o16..o16 + 4].copy_from_slice(&q[0].to_le_bytes());
            rot_bytes[o16 + 4..o16 + 8].copy_from_slice(&q[1].to_le_bytes());
            rot_bytes[o16 + 8..o16 + 12].copy_from_slice(&q[2].to_le_bytes());
            rot_bytes[o16 + 12..o16 + 16].copy_from_slice(&q[3].to_le_bytes());

            scale_bytes[o12..o12 + 4].copy_from_slice(&inst.scale[0].to_le_bytes());
            scale_bytes[o12 + 4..o12 + 8].copy_from_slice(&inst.scale[1].to_le_bytes());
            scale_bytes[o12 + 8..o12 + 12].copy_from_slice(&inst.scale[2].to_le_bytes());
        }

        let trans_acc = self.push_instance_accessor(
            base_offset,
            trans_len,
            count,
            "VEC3",
            Some((t_min, t_max)),
        );
        let rot_acc =
            self.push_instance_accessor(base_offset + trans_len, rot_len, count, "VEC4", None);
        let scale_acc = self.push_instance_accessor(
            base_offset + trans_len + rot_len,
            scale_len,
            count,
            "VEC3",
            None,
        );
        self.extensions_used.insert("EXT_mesh_gpu_instancing");
        json!({
            "TRANSLATION": trans_acc,
            "ROTATION": rot_acc,
            "SCALE": scale_acc
        })
    }

    fn push_accessor(
        &mut self,
        byte_offset: usize,
        byte_length: usize,
        count: usize,
        kind: &str,
        bounds: Option<([f32; 3], [f32; 3])>,
    ) -> usize {
        let view = self.views.len();
        self.views.push(json!({
            "buffer": 0,
            "byteOffset": byte_offset,
            "byteLength": byte_length,
            "target": 34962
        }));
        let id = self.accessors.len();
        let mut accessor = json!({
            "bufferView": view,
            "componentType": 5126,
            "count": count,
            "type": kind
        });
        if let Some((lo, hi)) = bounds {
            accessor["min"] = json!(lo);
            accessor["max"] = json!(hi);
        }
        self.accessors.push(accessor);
        id
    }

    fn write_primitive(
        &mut self,
        mesh: &PolyMesh,
        normals: &[[[f32; 3]; 3]],
        tris: &[(FaceId, [usize; 3], usize)],
        mat_index: usize,
    ) -> Result<Value, ModelError> {
        while !self.data.len().is_multiple_of(4) {
            self.data.push(0);
        }
        let corner_count = tris.len() * 3;
        let pos_len = corner_count * 12;
        let norm_len = corner_count * 12;
        let uv0_len = corner_count * 8;
        let base_offset = self.data.len();
        self.data
            .resize(base_offset + pos_len + norm_len + uv0_len, 0);

        let (pos_bytes, rest) = self.data[base_offset..].split_at_mut(pos_len);
        let (norm_bytes, uv0_bytes) = rest.split_at_mut(norm_len);

        let mut pos_min = [f32::INFINITY; 3];
        let mut pos_max = [f32::NEG_INFINITY; 3];
        let mut c_idx = 0usize;

        for &(face_id, tri, tri_idx) in tris {
            let face = &mesh.faces[&face_id];
            for (k, corner) in tri.into_iter().enumerate() {
                let p = mesh.vertices[&face.vertices[corner]];
                if !p[0].is_finite() || !p[1].is_finite() || !p[2].is_finite() {
                    return Err(invalid("non-finite vertex position in scene asset"));
                }
                for j in 0..3 {
                    pos_min[j] = pos_min[j].min(p[j]);
                    pos_max[j] = pos_max[j].max(p[j]);
                }
                let o12 = c_idx * 12;
                pos_bytes[o12..o12 + 4].copy_from_slice(&p[0].to_le_bytes());
                pos_bytes[o12 + 4..o12 + 8].copy_from_slice(&p[1].to_le_bytes());
                pos_bytes[o12 + 8..o12 + 12].copy_from_slice(&p[2].to_le_bytes());

                let n = normals[tri_idx][k];
                if !n[0].is_finite() || !n[1].is_finite() || !n[2].is_finite() {
                    return Err(invalid("non-finite corner normal in scene asset"));
                }
                norm_bytes[o12..o12 + 4].copy_from_slice(&n[0].to_le_bytes());
                norm_bytes[o12 + 4..o12 + 8].copy_from_slice(&n[1].to_le_bytes());
                norm_bytes[o12 + 8..o12 + 12].copy_from_slice(&n[2].to_le_bytes());

                let uv = face.corner_uvs[corner];
                if !uv[0].is_finite() || !uv[1].is_finite() {
                    return Err(invalid("non-finite corner UV in scene asset"));
                }
                let o8 = c_idx * 8;
                uv0_bytes[o8..o8 + 4].copy_from_slice(&uv[0].to_le_bytes());
                uv0_bytes[o8 + 4..o8 + 8].copy_from_slice(&uv[1].to_le_bytes());

                c_idx += 1;
            }
        }

        let pos_acc = self.push_accessor(
            base_offset,
            pos_len,
            corner_count,
            "VEC3",
            Some((pos_min, pos_max)),
        );
        let norm_acc =
            self.push_accessor(base_offset + pos_len, norm_len, corner_count, "VEC3", None);
        let uv0_acc = self.push_accessor(
            base_offset + pos_len + norm_len,
            uv0_len,
            corner_count,
            "VEC2",
            None,
        );

        Ok(json!({
            "attributes": {
                "POSITION": pos_acc,
                "NORMAL": norm_acc,
                "TEXCOORD_0": uv0_acc
            },
            "material": mat_index,
            "mode": 4
        }))
    }

    fn add_asset_mesh(
        &mut self,
        asset_name: &str,
        asset: &SceneAsset,
    ) -> Result<usize, ModelError> {
        validate(&asset.mesh)?;
        if asset.mesh.faces.is_empty() {
            return Err(invalid(format!(
                "scene asset '{asset_name}' mesh has no faces"
            )));
        }
        let (normals, face_tris) = shading::corner_normals_with_face_triangles(&asset.mesh)?;
        if face_tris.is_empty() {
            return Err(invalid(format!(
                "scene asset '{asset_name}' triangulated to zero triangles"
            )));
        }

        let mut groups = BTreeMap::<u32, Vec<(FaceId, [usize; 3], usize)>>::new();
        for (tri_idx, (face_id, tri)) in face_tris.into_iter().enumerate() {
            let mat_id = asset.mesh.faces[&face_id].material;
            groups
                .entry(mat_id)
                .or_default()
                .push((face_id, tri, tri_idx));
        }

        let mut primitives = Vec::with_capacity(groups.len());
        for (mat_id, tris) in &groups {
            let mat = asset.materials.get(mat_id).cloned().unwrap_or_default();
            validate_material(&mat)?;
            let mat_index = self.intern_material(*mat_id, &mat);
            primitives.push(self.write_primitive(&asset.mesh, &normals, tris, mat_index)?);
        }

        let mesh_index = self.meshes.len();
        self.meshes.push(json!({
            "name": asset_name,
            "primitives": primitives
        }));
        Ok(mesh_index)
    }
}

fn pack_glb_container(root: &Value, mut data: Vec<u8>) -> Result<Vec<u8>, ModelError> {
    let mut json_bytes = serde_json::to_vec(root).map_err(|e| invalid(e.to_string()))?;
    while !json_bytes.len().is_multiple_of(4) {
        json_bytes.push(b' ');
    }
    while !data.len().is_multiple_of(4) {
        data.push(0);
    }
    let total_size = 12 + 8 + json_bytes.len() + 8 + data.len();
    let total_u32 = u32::try_from(total_size).map_err(|_| unsupported("GLB exceeds u32 length"))?;
    let mut out = Vec::with_capacity(total_size);
    out.extend_from_slice(b"glTF");
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&total_u32.to_le_bytes());
    out.extend_from_slice(&(json_bytes.len() as u32).to_le_bytes());
    out.extend_from_slice(&GLB_CHUNK_JSON.to_le_bytes());
    out.extend_from_slice(&json_bytes);
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(&GLB_CHUNK_BIN.to_le_bytes());
    out.extend_from_slice(&data);
    Ok(out)
}

/// Options for scene GLB export ([`export_scene_glb_with_options`]).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SceneGlbOptions {
    /// When `true`, prototypes with 2 or more instances are collapsed into a single glTF node
    /// carrying the `EXT_mesh_gpu_instancing` extension (`TRANSLATION`, `ROTATION`, `SCALE`
    /// accessors) instead of one node per instance.
    #[serde(default)]
    pub gpu_instancing: bool,
}

/// Export an instanced `SceneGraph` to glTF 2.0 `.glb` bytes with deduplicated prototype meshes
/// and PBR materials under a Z-up → Y-up root node (`Rx(-90°)`).
pub fn export_scene_glb(graph: &SceneGraph) -> Result<Vec<u8>, ModelError> {
    export_scene_glb_with_options(graph, &SceneGlbOptions::default())
}

/// Export an instanced `SceneGraph` to glTF 2.0 `.glb` bytes using `EXT_mesh_gpu_instancing`
/// (`TRANSLATION`, `ROTATION`, `SCALE` accessors) for repeated prototypes (2+ instances).
pub fn export_scene_glb_instanced(graph: &SceneGraph) -> Result<Vec<u8>, ModelError> {
    export_scene_glb_with_options(
        graph,
        &SceneGlbOptions {
            gpu_instancing: true,
        },
    )
}

/// Export an instanced `SceneGraph` to glTF 2.0 `.glb` bytes with configurable options.
pub fn export_scene_glb_with_options(
    graph: &SceneGraph,
    options: &SceneGlbOptions,
) -> Result<Vec<u8>, ModelError> {
    validate_label(&graph.name, "scene name", true)?;
    if graph.assets.is_empty() || graph.assets.len() > MAX_SCENE_ASSETS {
        return Err(invalid(format!(
            "scene must define 1..={MAX_SCENE_ASSETS} assets"
        )));
    }
    if graph.instances.is_empty() || graph.instances.len() > MAX_SCENE_INSTANCES {
        return Err(invalid(format!(
            "scene must contain 1..={MAX_SCENE_INSTANCES} instances"
        )));
    }

    let mut seen_names = BTreeSet::new();
    let mut referenced_assets = BTreeSet::new();
    let mut normalized_quats = Vec::with_capacity(graph.instances.len());

    for inst in &graph.instances {
        validate_label(&inst.name, "instance name", false)?;
        validate_label(&inst.layer, "instance layer", true)?;
        if !seen_names.insert(inst.name.as_str()) {
            return Err(invalid(format!("duplicate instance name '{}'", inst.name)));
        }
        if !graph.assets.contains_key(&inst.asset) {
            return Err(invalid(format!(
                "instance '{}' references unknown asset '{}'",
                inst.name, inst.asset
            )));
        }
        let unit_q = validate_instance_transform(inst)?;
        normalized_quats.push(unit_q);
        referenced_assets.insert(inst.asset.as_str());
    }

    let mut builder = SceneGlbBuilder::default();
    let mut asset_mesh_index = BTreeMap::<&str, usize>::new();

    for asset_name in referenced_assets {
        validate_label(asset_name, "asset name", false)?;
        let asset = &graph.assets[asset_name];
        let mesh_index = builder.add_asset_mesh(asset_name, asset)?;
        asset_mesh_index.insert(asset_name, mesh_index);
    }

    let root_name = if graph.name.is_empty() {
        "scene"
    } else {
        graph.name.as_str()
    };
    let mut nodes = vec![Value::Null];

    if options.gpu_instancing {
        let mut by_asset: BTreeMap<&str, Vec<(&SceneInstance, [f64; 4])>> = BTreeMap::new();
        for (inst, unit_q) in graph.instances.iter().zip(normalized_quats) {
            by_asset
                .entry(inst.asset.as_str())
                .or_default()
                .push((inst, unit_q));
        }
        for (asset_name, group) in by_asset {
            let mesh_index = asset_mesh_index[asset_name];
            if group.len() == 1 {
                let (inst, unit_q) = group[0];
                nodes.push(json!({
                    "name": inst.name,
                    "mesh": mesh_index,
                    "translation": inst.translation,
                    "rotation": unit_q,
                    "scale": inst.scale,
                    "extras": {
                        "mold_asset": inst.asset,
                        "mold_layer": inst.layer
                    }
                }));
            } else {
                let attributes = builder.write_gpu_instancing_attributes(&group);
                nodes.push(json!({
                    "name": format!("{asset_name}_instances"),
                    "mesh": mesh_index,
                    "extensions": {
                        "EXT_mesh_gpu_instancing": {
                            "attributes": attributes
                        }
                    },
                    "extras": {
                        "mold_asset": asset_name,
                        "mold_instance_count": group.len()
                    }
                }));
            }
        }
    } else {
        for (inst, unit_q) in graph.instances.iter().zip(normalized_quats) {
            let mesh_index = asset_mesh_index[inst.asset.as_str()];
            nodes.push(json!({
                "name": inst.name,
                "mesh": mesh_index,
                "translation": inst.translation,
                "rotation": unit_q,
                "scale": inst.scale,
                "extras": {
                    "mold_asset": inst.asset,
                    "mold_layer": inst.layer
                }
            }));
        }
    }

    while !builder.data.len().is_multiple_of(4) {
        builder.data.push(0);
    }

    let children: Vec<usize> = (1..nodes.len()).collect();
    nodes[0] = json!({
        "name": root_name,
        "rotation": [
            -std::f64::consts::FRAC_1_SQRT_2,
            0.0,
            0.0,
            std::f64::consts::FRAC_1_SQRT_2
        ],
        "children": children
    });

    let mut root = json!({
        "asset": {
            "version": "2.0",
            "generator": "mold"
        },
        "scene": 0,
        "scenes": [{ "nodes": [0] }],
        "nodes": nodes,
        "meshes": builder.meshes,
        "materials": builder.materials,
        "buffers": [{ "byteLength": builder.data.len() }],
        "bufferViews": builder.views,
        "accessors": builder.accessors
    });
    if !builder.extensions_used.is_empty() {
        root["extensionsUsed"] = json!(builder.extensions_used.into_iter().collect::<Vec<_>>());
    }

    pack_glb_container(&root, builder.data)
}

fn read_u32_le(bytes: &[u8], offset: usize) -> Result<u32, ModelError> {
    let slice: [u8; 4] = bytes
        .get(offset..offset + 4)
        .and_then(|s| s.try_into().ok())
        .ok_or_else(|| invalid("unexpected end of GLB data"))?;
    Ok(u32::from_le_bytes(slice))
}

/// Parse and verify an exported instanced scene `.glb`, returning structural summary counts.
pub fn verify_scene_glb(bytes: &[u8]) -> Result<SceneGlbSummary, ModelError> {
    if bytes.len() < 28 {
        return Err(invalid("GLB payload is too small"));
    }
    let magic = read_u32_le(bytes, 0)?;
    let version = read_u32_le(bytes, 4)?;
    let declared_len = read_u32_le(bytes, 8)? as usize;
    if magic != GLB_MAGIC || version != 2 || declared_len != bytes.len() {
        return Err(invalid("invalid GLB header"));
    }

    let mut offset = 12usize;
    let json_len = read_u32_le(bytes, offset)? as usize;
    let json_type = read_u32_le(bytes, offset + 4)?;
    offset += 8;
    if json_type != GLB_CHUNK_JSON || !json_len.is_multiple_of(4) || json_len > bytes.len() - offset
    {
        return Err(invalid("invalid GLB JSON chunk"));
    }
    let json_chunk = &bytes[offset..offset + json_len];
    offset += json_len;

    if bytes.len() - offset < 8 {
        return Err(invalid("missing GLB BIN chunk header"));
    }
    let bin_len = read_u32_le(bytes, offset)? as usize;
    let bin_type = read_u32_le(bytes, offset + 4)?;
    offset += 8;
    if bin_type != GLB_CHUNK_BIN || !bin_len.is_multiple_of(4) || bin_len != bytes.len() - offset {
        return Err(invalid("invalid GLB BIN chunk"));
    }

    let json_str = std::str::from_utf8(json_chunk)
        .map_err(|_| invalid("GLB JSON chunk is not valid UTF-8"))?;
    let doc: Value = serde_json::from_str(json_str)
        .map_err(|e| invalid(format!("invalid GLB JSON payload: {e}")))?;

    if doc
        .get("asset")
        .and_then(|a| a.get("version"))
        .and_then(Value::as_str)
        != Some("2.0")
    {
        return Err(invalid("GLB asset.version must be 2.0"));
    }

    let buffers = doc
        .get("buffers")
        .and_then(Value::as_array)
        .ok_or_else(|| invalid("GLB missing buffers array"))?;
    if buffers.len() != 1 {
        return Err(invalid("GLB must contain exactly one embedded buffer"));
    }
    let declared_buf_len = buffers[0]
        .get("byteLength")
        .and_then(Value::as_u64)
        .and_then(|v| usize::try_from(v).ok())
        .ok_or_else(|| invalid("invalid buffer byteLength"))?;
    if declared_buf_len > bin_len || bin_len - declared_buf_len > 3 {
        return Err(invalid("GLB buffer byteLength does not match BIN chunk"));
    }

    let meshes = doc
        .get("meshes")
        .and_then(Value::as_array)
        .ok_or_else(|| invalid("GLB missing meshes array"))?;
    if meshes.is_empty() {
        return Err(invalid("GLB must contain at least one mesh"));
    }
    for mesh in meshes {
        let primitives = mesh
            .get("primitives")
            .and_then(Value::as_array)
            .ok_or_else(|| invalid("GLB mesh missing primitives array"))?;
        if primitives.is_empty() {
            return Err(invalid("GLB mesh must contain at least one primitive"));
        }
    }

    let nodes = doc
        .get("nodes")
        .and_then(Value::as_array)
        .ok_or_else(|| invalid("GLB missing nodes array"))?;
    if nodes.is_empty() {
        return Err(invalid("GLB must contain at least one node"));
    }

    let accessors = doc
        .get("accessors")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);

    let mut instance_node_count = 0usize;
    for node in nodes {
        if let Some(mesh_val) = node.get("mesh") {
            let mesh_idx = mesh_val
                .as_u64()
                .and_then(|v| usize::try_from(v).ok())
                .ok_or_else(|| invalid("node mesh index must be a non-negative integer"))?;
            if mesh_idx >= meshes.len() {
                return Err(invalid("node mesh index out of bounds"));
            }
            if let Some(gpu_inst) = node
                .get("extensions")
                .and_then(|e| e.get("EXT_mesh_gpu_instancing"))
            {
                let attrs = gpu_inst
                    .get("attributes")
                    .and_then(Value::as_object)
                    .ok_or_else(|| invalid("EXT_mesh_gpu_instancing missing attributes object"))?;
                let mut count_opt: Option<usize> = None;
                for attr_name in ["TRANSLATION", "ROTATION", "SCALE"] {
                    if let Some(acc_val) = attrs.get(attr_name) {
                        let acc_idx = acc_val
                            .as_u64()
                            .and_then(|v| usize::try_from(v).ok())
                            .ok_or_else(|| {
                                invalid("EXT_mesh_gpu_instancing attribute index must be unsigned integer")
                            })?;
                        let acc = accessors.get(acc_idx).ok_or_else(|| {
                            invalid("EXT_mesh_gpu_instancing accessor index out of bounds")
                        })?;
                        let acc_count = acc
                            .get("count")
                            .and_then(Value::as_u64)
                            .and_then(|v| usize::try_from(v).ok())
                            .ok_or_else(|| {
                                invalid("EXT_mesh_gpu_instancing accessor missing valid count")
                            })?;
                        if let Some(prev) = count_opt
                            && prev != acc_count
                        {
                            return Err(invalid(
                                "EXT_mesh_gpu_instancing attribute accessor counts mismatch",
                            ));
                        }
                        count_opt = Some(acc_count);
                    }
                }
                let inst_count = count_opt.ok_or_else(|| {
                    invalid("EXT_mesh_gpu_instancing requires at least one TRS attribute accessor")
                })?;
                if inst_count == 0 {
                    return Err(invalid(
                        "EXT_mesh_gpu_instancing instance count must be > 0",
                    ));
                }
                instance_node_count += inst_count;
            } else {
                instance_node_count += 1;
            }
        }
        if let Some(children) = node.get("children") {
            let arr = children
                .as_array()
                .ok_or_else(|| invalid("node children must be an array"))?;
            for child in arr {
                let child_idx = child
                    .as_u64()
                    .and_then(|v| usize::try_from(v).ok())
                    .ok_or_else(|| invalid("node child index must be a non-negative integer"))?;
                if child_idx >= nodes.len() {
                    return Err(invalid("node child index out of bounds"));
                }
            }
        }
    }
    if instance_node_count == 0 {
        return Err(invalid("GLB scene has no instanced mesh nodes"));
    }

    let material_count = match doc.get("materials") {
        None => 0,
        Some(v) => v
            .as_array()
            .ok_or_else(|| invalid("GLB materials field must be an array"))?
            .len(),
    };

    Ok(SceneGlbSummary {
        mesh_count: meshes.len(),
        node_count: nodes.len(),
        instance_node_count,
        material_count,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::{GameOperation, HeightfieldDiagonal, Surface};

    fn create_surface(surface: Surface) -> PolyMesh {
        let op = GameOperation::Create {
            surface,
            origin: [0.0, 0.0, 0.0],
            material: 0,
        };
        crate::game::plan(&PolyMesh::default(), &op)
            .expect("surface creation should succeed")
            .topology
    }

    #[test]
    fn scatter_on_terrain_enforces_spacing_slope_height_and_exclusions() {
        // 20x20 terrain spanning [-10, 10] x [-10, 10] with a gentle ramp on x <= 2
        // (slope ~11.3 deg, z in [0.0, 2.4]) and a steep cliff on x >= 4 (slope ~63.4 deg).
        let nx = 10usize;
        let ny = 10usize;
        let mut heights = Vec::with_capacity((nx + 1) * (ny + 1));
        for _y in 0..=ny {
            for x in 0..=nx {
                let px = (x as f32 / nx as f32 - 0.5) * 20.0;
                let h = if px <= 2.0 {
                    0.2 * (px + 10.0)
                } else {
                    2.4 + 2.0 * (px - 2.0)
                };
                heights.push(h);
            }
        }

        let terrain = create_surface(Surface::Heightfield {
            size: [20.0, 20.0],
            divisions: [nx as u32, ny as u32],
            heights,
            diagonal: HeightfieldDiagonal::SouthwestNortheast,
            base: None,
        });

        let circle_center = [-4.0_f32, 0.0_f32];
        let circle_radius = 3.0_f32;
        let options = ScatterOptions {
            seed: 1337,
            min_spacing: 1.5,
            max_instances: 32,
            region: None,
            min_height: Some(0.2),
            max_height: Some(3.0),
            max_slope_deg: 25.0,
            align_to_normal: 0.5,
            yaw_range_deg: [0.0, 360.0],
            scale_range: [0.8, 1.2],
            sink_offset: 0.0,
            exclusion_zones: vec![ExclusionZone::Circle {
                center: circle_center,
                radius: circle_radius,
            }],
        };

        let instances = scatter_on_surface(&terrain, "rock", "rocks", &options)
            .expect("scatter should succeed");
        assert!(
            instances.len() >= 10,
            "expected substantial scatter population, got {}",
            instances.len()
        );
        assert!(instances.len() <= options.max_instances);

        for (i, inst) in instances.iter().enumerate() {
            assert_eq!(inst.asset, "rock");
            assert_eq!(inst.layer, "rocks");
            assert_eq!(inst.name, format!("rocks_{i}"));

            let x = inst.translation[0];
            let y = inst.translation[1];
            let z = inst.translation[2];

            // Outside circle exclusion zone.
            let dist_circle = (x - circle_center[0]).hypot(y - circle_center[1]);
            assert!(
                dist_circle >= circle_radius - 1e-4,
                "instance {i} violated exclusion circle: dist={dist_circle}"
            );

            // Height mask enforced.
            assert!(
                (0.2 - 1e-4..=3.0 + 1e-4).contains(&z),
                "instance {i} violated height bounds: z={z}"
            );

            // Sits on terrain surface and respects max slope.
            let (sampled_z, normal) = sample_surface_height(&terrain, [x, y])
                .expect("sample_surface_height should succeed")
                .expect("scattered instance must hit terrain");
            assert!(
                (z - sampled_z).abs() < 1e-4,
                "instance {i} z={z} does not match terrain z={sampled_z}"
            );
            let slope_deg = f64::from(normal[2]).clamp(-1.0, 1.0).acos().to_degrees();
            assert!(
                slope_deg <= 25.0 + 1e-3,
                "instance {i} exceeded max_slope_deg: slope={slope_deg}"
            );

            // Unit quaternion and valid scale.
            let q = inst.rotation_quat;
            let q_len = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]).sqrt();
            assert!(
                (q_len - 1.0).abs() < 1e-5,
                "instance {i} quaternion not unit: len={q_len}"
            );
            assert!(
                (0.8 - 1e-5..=1.2 + 1e-5).contains(&inst.scale[0]),
                "instance {i} scale out of range: {:?}",
                inst.scale
            );

            // Pairwise XY spacing >= min_spacing - 1e-4.
            for (j, other) in instances.iter().enumerate().skip(i + 1) {
                let d_xy = (x - other.translation[0]).hypot(y - other.translation[1]);
                assert!(
                    d_xy >= options.min_spacing - 1e-4,
                    "instances {i} and {j} closer than min_spacing: {d_xy}"
                );
            }
        }

        // Bit-identical determinism with the same seed.
        let repeated = scatter_on_surface(&terrain, "rock", "rocks", &options)
            .expect("repeated scatter should succeed");
        assert_eq!(instances, repeated);
    }

    #[test]
    fn export_scene_glb_deduplicates_prototype_meshes_across_instances() {
        let terrain = create_surface(Surface::Heightfield {
            size: [20.0, 20.0],
            divisions: [4, 4],
            heights: vec![0.0; 25],
            diagonal: HeightfieldDiagonal::SouthwestNortheast,
            base: None,
        });
        let rock = create_surface(Surface::Icosphere {
            radius: 0.5,
            subdivisions: 1,
        });

        let terrain_mat = Material {
            name: Some("terrain_grass".into()),
            base_color: [0.22, 0.48, 0.2, 1.0],
            metallic: 0.0,
            roughness: 0.9,
            ..Material::default()
        };
        let rock_mat = Material {
            name: Some("granite_rock".into()),
            base_color: [0.45, 0.44, 0.42, 1.0],
            metallic: 0.0,
            roughness: 0.85,
            ..Material::default()
        };

        let mut assets = BTreeMap::new();
        assets.insert(
            "terrain".into(),
            SceneAsset {
                mesh: terrain.clone(),
                materials: BTreeMap::from([(0, terrain_mat)]),
            },
        );
        assets.insert(
            "rock".into(),
            SceneAsset {
                mesh: rock,
                materials: BTreeMap::from([(0, rock_mat)]),
            },
        );

        let mut instances = vec![SceneInstance {
            name: "terrain_0".into(),
            asset: "terrain".into(),
            layer: "ground".into(),
            translation: [0.0, 0.0, 0.0],
            rotation_quat: [0.0, 0.0, 0.0, 1.0],
            scale: [1.0, 1.0, 1.0],
        }];

        let rock_scatter = scatter_on_surface(
            &terrain,
            "rock",
            "rocks",
            &ScatterOptions {
                seed: 7,
                min_spacing: 2.0,
                max_instances: 11,
                ..ScatterOptions::default()
            },
        )
        .expect("rock scatter should succeed");
        assert_eq!(rock_scatter.len(), 11);
        instances.extend(rock_scatter);
        assert_eq!(instances.len(), 12);

        let graph = SceneGraph {
            name: "valley_scene".into(),
            assets,
            instances,
        };

        let (lo, hi) = scene_bounds(&graph).expect("scene_bounds should succeed");
        assert!(lo[0] <= -9.9 && hi[0] >= 9.9);
        assert!(lo[1] <= -9.9 && hi[1] >= 9.9);

        let glb = export_scene_glb(&graph).expect("export_scene_glb should succeed");
        let summary = verify_scene_glb(&glb).expect("verify_scene_glb should succeed");
        assert_eq!(summary.mesh_count, 2);
        assert_eq!(summary.instance_node_count, 12);
        assert_eq!(summary.node_count, 13);
        assert_eq!(summary.material_count, 2);

        let check = crate::export_checks::check_glb_bytes(&glb)
            .expect("export_checks::check_glb_bytes should accept instanced scene GLB");
        assert_eq!(
            check["ok"],
            json!(true),
            "check_glb_bytes reported issues: {check}"
        );
    }
}
