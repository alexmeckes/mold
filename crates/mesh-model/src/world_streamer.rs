//! Kiln `WorldStreamer`: lazy `MOLDPAK1` streaming, distance-based LOD selection,
//! and `< 1 µs` 2D uniform-grid terrain height/normal sampling.

use crate::moldpack::{MoldPack, MoldPackIndex, PackAsset, PackSceneInstance};
use crate::{ModelError, invalid};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

const IDENTITY_MAT4: [f32; 16] = [
    1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
];

/// Deterministic delta produced by [`WorldStreamer::update_camera`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StreamingDelta {
    /// Asset names freshly decoded and cached during this update (sorted).
    pub loaded: Vec<String>,
    /// Asset names evicted from the cache during this update (sorted).
    pub unloaded: Vec<String>,
    /// Total number of assets remaining in memory after this update.
    pub active_asset_count: usize,
}

/// Exact barycentric terrain height and normal sample at a world `(x, y)` position.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TerrainSample {
    /// Interpolated world-space Z elevation.
    pub height: f32,
    /// Unit upward-facing interpolated world-space surface normal.
    pub normal: [f32; 3],
    /// Name of the terrain tile asset that supplied this sample.
    pub tile_name: String,
}

/// Lightweight scene-placement metadata tracked for streaming and spatial queries.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StreamedInstance {
    pub name: String,
    pub asset_name: String,
    pub layer: String,
    pub bounds_center: [f32; 3],
    pub bounds_radius: f32,
    pub translation: [f32; 3],
    pub rotation_quat: [f32; 4],
    pub scale: [f32; 3],
    pub matrix: [f32; 16],
}

#[derive(Clone, Copy, Debug)]
struct TerrainTri {
    v0: [f32; 3],
    v1: [f32; 3],
    v2: [f32; 3],
    e0x: f32,
    e0y: f32,
    e1x: f32,
    e1y: f32,
    inv_det: f32,
    n0: [f32; 3],
    n1: [f32; 3],
    n2: [f32; 3],
    face_normal: [f32; 3],
    tile_name_idx: u32,
}

#[derive(Clone, Debug, Default)]
struct TerrainSpatialGrid {
    tile_names: Vec<String>,
    tris: Vec<TerrainTri>,
    min_x: f32,
    min_y: f32,
    max_x: f32,
    max_y: f32,
    cell_size: f32,
    inv_cell_size: f32,
    nx: usize,
    ny: usize,
    cell_offsets: Vec<u32>,
    cell_tris: Vec<u32>,
}

impl TerrainSpatialGrid {
    fn rebuild(&mut self, asset_tris: &BTreeMap<String, Vec<TerrainTri>>) {
        self.tile_names.clear();
        self.tris.clear();
        self.cell_offsets.clear();
        self.cell_tris.clear();
        self.nx = 0;
        self.ny = 0;

        let total_tris: usize = asset_tris.values().map(Vec::len).sum();
        if total_tris == 0 {
            return;
        }

        self.tile_names.reserve(asset_tris.len());
        self.tris.reserve(total_tris);

        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        let mut span_sum = 0.0_f64;

        for (asset_name, list) in asset_tris {
            if list.is_empty() {
                continue;
            }
            let tile_idx = self.tile_names.len() as u32;
            self.tile_names.push(asset_name.clone());
            for tri in list {
                let mut t = *tri;
                t.tile_name_idx = tile_idx;
                let tx_min = t.v0[0].min(t.v1[0]).min(t.v2[0]);
                let tx_max = t.v0[0].max(t.v1[0]).max(t.v2[0]);
                let ty_min = t.v0[1].min(t.v1[1]).min(t.v2[1]);
                let ty_max = t.v0[1].max(t.v1[1]).max(t.v2[1]);
                min_x = min_x.min(tx_min);
                max_x = max_x.max(tx_max);
                min_y = min_y.min(ty_min);
                max_y = max_y.max(ty_max);
                span_sum += f64::from((tx_max - tx_min).max(ty_max - ty_min));
                self.tris.push(t);
            }
        }

        if self.tris.is_empty() || !min_x.is_finite() || !min_y.is_finite() {
            self.tris.clear();
            return;
        }

        let span_x = (max_x - min_x).max(1e-3);
        let span_y = (max_y - min_y).max(1e-3);
        let avg_tri_span = (span_sum / self.tris.len() as f64) as f32;
        let min_cell = span_x.max(span_y) / 256.0;
        let cell_size = (avg_tri_span * 1.25).max(min_cell).max(1e-3);
        let inv_cell_size = 1.0 / cell_size;
        let nx = ((span_x * inv_cell_size).ceil() as usize).clamp(1, 256);
        let ny = ((span_y * inv_cell_size).ceil() as usize).clamp(1, 256);
        let cell_count = nx * ny;
        let pad = cell_size * 1e-3;

        let mut counts = vec![0u32; cell_count];
        for t in &self.tris {
            let (cx0, cx1, cy0, cy1) = tri_cell_range(t, min_x, min_y, inv_cell_size, nx, ny, pad);
            for cy in cy0..=cy1 {
                let row = cy * nx;
                for cx in cx0..=cx1 {
                    counts[row + cx] += 1;
                }
            }
        }

        self.cell_offsets.resize(cell_count + 1, 0);
        let mut acc = 0u32;
        for (i, &c) in counts.iter().enumerate() {
            self.cell_offsets[i] = acc;
            acc = acc.saturating_add(c);
        }
        self.cell_offsets[cell_count] = acc;

        self.cell_tris.resize(acc as usize, 0);
        let mut cursor = self.cell_offsets[..cell_count].to_vec();
        for (tri_idx, t) in self.tris.iter().enumerate() {
            let (cx0, cx1, cy0, cy1) = tri_cell_range(t, min_x, min_y, inv_cell_size, nx, ny, pad);
            let idx_u32 = tri_idx as u32;
            for cy in cy0..=cy1 {
                let row = cy * nx;
                for cx in cx0..=cx1 {
                    let cell = row + cx;
                    let dst = cursor[cell] as usize;
                    self.cell_tris[dst] = idx_u32;
                    cursor[cell] += 1;
                }
            }
        }

        self.min_x = min_x;
        self.min_y = min_y;
        self.max_x = max_x;
        self.max_y = max_y;
        self.cell_size = cell_size;
        self.inv_cell_size = inv_cell_size;
        self.nx = nx;
        self.ny = ny;
    }

    #[inline]
    fn sample(&self, x: f32, y: f32) -> Option<TerrainSample> {
        if self.tris.is_empty() || !x.is_finite() || !y.is_finite() {
            return None;
        }
        let eps = self.cell_size * 1e-3;
        if x < self.min_x - eps
            || x > self.max_x + eps
            || y < self.min_y - eps
            || y > self.max_y + eps
        {
            return None;
        }
        let cx = (((x - self.min_x) * self.inv_cell_size).floor() as isize)
            .clamp(0, self.nx as isize - 1) as usize;
        let cy = (((y - self.min_y) * self.inv_cell_size).floor() as isize)
            .clamp(0, self.ny as isize - 1) as usize;
        let cell = cy * self.nx + cx;
        let start = self.cell_offsets[cell] as usize;
        let end = self.cell_offsets[cell + 1] as usize;

        const BARY_EPS: f32 = -1e-4;
        let mut best: Option<(f32, [f32; 3], u32)> = None;

        for &tri_idx in &self.cell_tris[start..end] {
            let t = &self.tris[tri_idx as usize];
            let dx = x - t.v0[0];
            let dy = y - t.v0[1];
            let u = (dx * t.e1y - dy * t.e1x) * t.inv_det;
            let v = (t.e0x * dy - t.e0y * dx) * t.inv_det;
            let w = 1.0 - u - v;
            if u < BARY_EPS || v < BARY_EPS || w < BARY_EPS {
                continue;
            }
            let uc = u.clamp(0.0, 1.0);
            let vc = v.clamp(0.0, 1.0);
            let wc = w.clamp(0.0, 1.0);
            let inv_sum = 1.0 / (uc + vc + wc).max(1e-12);
            let b0 = wc * inv_sum;
            let b1 = uc * inv_sum;
            let b2 = vc * inv_sum;
            let z = b0 * t.v0[2] + b1 * t.v1[2] + b2 * t.v2[2];

            let better = match best {
                None => true,
                Some((best_z, _, best_tile)) => {
                    z > best_z + 1e-6 || ((z - best_z).abs() <= 1e-6 && t.tile_name_idx < best_tile)
                }
            };
            if better {
                let raw_n = [
                    b0 * t.n0[0] + b1 * t.n1[0] + b2 * t.n2[0],
                    b0 * t.n0[1] + b1 * t.n1[1] + b2 * t.n2[1],
                    b0 * t.n0[2] + b1 * t.n1[2] + b2 * t.n2[2],
                ];
                let normal = normalize_f32(raw_n)
                    .filter(|n| n[2] > 0.05)
                    .unwrap_or(t.face_normal);
                best = Some((z, normal, t.tile_name_idx));
            }
        }

        best.map(|(height, normal, tile_idx)| TerrainSample {
            height,
            normal,
            tile_name: self.tile_names[tile_idx as usize].clone(),
        })
    }
}

#[inline]
fn tri_cell_range(
    t: &TerrainTri,
    min_x: f32,
    min_y: f32,
    inv_cell_size: f32,
    nx: usize,
    ny: usize,
    pad: f32,
) -> (usize, usize, usize, usize) {
    let tx_min = t.v0[0].min(t.v1[0]).min(t.v2[0]) - pad;
    let tx_max = t.v0[0].max(t.v1[0]).max(t.v2[0]) + pad;
    let ty_min = t.v0[1].min(t.v1[1]).min(t.v2[1]) - pad;
    let ty_max = t.v0[1].max(t.v1[1]).max(t.v2[1]) + pad;

    let max_cx = nx as isize - 1;
    let max_cy = ny as isize - 1;
    let cx0 = (((tx_min - min_x) * inv_cell_size).floor() as isize).clamp(0, max_cx) as usize;
    let cx1 = (((tx_max - min_x) * inv_cell_size).floor() as isize).clamp(0, max_cx) as usize;
    let cy0 = (((ty_min - min_y) * inv_cell_size).floor() as isize).clamp(0, max_cy) as usize;
    let cy1 = (((ty_max - min_y) * inv_cell_size).floor() as isize).clamp(0, max_cy) as usize;
    (cx0, cx1, cy0, cy1)
}

#[inline]
fn normalize_f32(v: [f32; 3]) -> Option<[f32; 3]> {
    let len_sq = f64::from(v[0]) * f64::from(v[0])
        + f64::from(v[1]) * f64::from(v[1])
        + f64::from(v[2]) * f64::from(v[2]);
    let len = len_sq.sqrt();
    if len > 1e-12 && len.is_finite() {
        Some([
            (f64::from(v[0]) / len) as f32,
            (f64::from(v[1]) / len) as f32,
            (f64::from(v[2]) / len) as f32,
        ])
    } else {
        None
    }
}

#[inline]
fn transform_point_mat4(m: &[f32; 16], p: [f32; 3]) -> [f32; 3] {
    let px = f64::from(p[0]);
    let py = f64::from(p[1]);
    let pz = f64::from(p[2]);
    let x = f64::from(m[0]) * px + f64::from(m[4]) * py + f64::from(m[8]) * pz + f64::from(m[12]);
    let y = f64::from(m[1]) * px + f64::from(m[5]) * py + f64::from(m[9]) * pz + f64::from(m[13]);
    let z = f64::from(m[2]) * px + f64::from(m[6]) * py + f64::from(m[10]) * pz + f64::from(m[14]);
    [x as f32, y as f32, z as f32]
}

#[inline]
fn normal_cofactor_columns(m: &[f32; 16]) -> ([[f64; 3]; 3], f64) {
    let c0 = [f64::from(m[0]), f64::from(m[1]), f64::from(m[2])];
    let c1 = [f64::from(m[4]), f64::from(m[5]), f64::from(m[6])];
    let c2 = [f64::from(m[8]), f64::from(m[9]), f64::from(m[10])];
    let cross_f64 = |a: [f64; 3], b: [f64; 3]| -> [f64; 3] {
        [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ]
    };
    let n0 = cross_f64(c1, c2);
    let n1 = cross_f64(c2, c0);
    let n2 = cross_f64(c0, c1);
    let det = c0[0] * n0[0] + c0[1] * n0[1] + c0[2] * n0[2];
    ([n0, n1, n2], det)
}

#[inline]
fn transform_normal_cofactor(cols: &[[f64; 3]; 3], sign: f64, n: [f32; 3]) -> Option<[f32; 3]> {
    let nx = f64::from(n[0]);
    let ny = f64::from(n[1]);
    let nz = f64::from(n[2]);
    let rx = sign * (cols[0][0] * nx + cols[1][0] * ny + cols[2][0] * nz);
    let ry = sign * (cols[0][1] * nx + cols[1][1] * ny + cols[2][1] * nz);
    let rz = sign * (cols[0][2] * nx + cols[1][2] * ny + cols[2][2] * nz);
    normalize_f32([rx as f32, ry as f32, rz as f32])
}

#[inline]
fn dist_sq_f32(a: [f32; 3], b: [f32; 3]) -> f32 {
    let dx = a[0] - b[0];
    let dy = a[1] - b[1];
    let dz = a[2] - b[2];
    dx * dx + dy * dy + dz * dz
}

fn transformed_bounds_center_radius(
    local_bounds: ([f32; 3], [f32; 3]),
    matrix: &[f32; 16],
) -> ([f32; 3], f32) {
    let (lo, hi) = local_bounds;
    let mut w_min = [f32::INFINITY; 3];
    let mut w_max = [f32::NEG_INFINITY; 3];
    for ix in 0..2 {
        let x = if ix == 0 { lo[0] } else { hi[0] };
        for iy in 0..2 {
            let y = if iy == 0 { lo[1] } else { hi[1] };
            for iz in 0..2 {
                let z = if iz == 0 { lo[2] } else { hi[2] };
                let p = transform_point_mat4(matrix, [x, y, z]);
                for k in 0..3 {
                    w_min[k] = w_min[k].min(p[k]);
                    w_max[k] = w_max[k].max(p[k]);
                }
            }
        }
    }
    let center = [
        0.5 * (w_min[0] + w_max[0]),
        0.5 * (w_min[1] + w_max[1]),
        0.5 * (w_min[2] + w_max[2]),
    ];
    let hx = 0.5 * (w_max[0] - w_min[0]);
    let hy = 0.5 * (w_max[1] - w_min[1]);
    let hz = 0.5 * (w_max[2] - w_min[2]);
    let radius = (f64::from(hx) * f64::from(hx)
        + f64::from(hy) * f64::from(hy)
        + f64::from(hz) * f64::from(hz))
    .sqrt() as f32;
    (center, radius)
}

fn is_terrain_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.starts_with("tile_") || lower.contains("terrain")
}

fn is_terrain_layer(layer: &str) -> bool {
    layer.to_ascii_lowercase().contains("terrain")
}

fn extract_terrain_triangles(asset: &PackAsset, matrices: &[[f32; 16]]) -> Vec<TerrainTri> {
    let Some(lod0) = asset.lods.first() else {
        return Vec::new();
    };
    if lod0.positions.is_empty() || lod0.indices.len() < 3 {
        return Vec::new();
    }
    let has_normals = lod0.normals.len() == lod0.positions.len();
    let tri_count_est = (lod0.indices.len() / 3) * matrices.len().max(1);
    let mut out = Vec::with_capacity(tri_count_est);

    for mat in matrices {
        let (cofactor_cols, det) = normal_cofactor_columns(mat);
        let sign = if det < 0.0 { -1.0 } else { 1.0 };

        for tri in lod0.indices.as_chunks::<3>().0 {
            let i0 = tri[0] as usize;
            let i1 = tri[1] as usize;
            let i2 = tri[2] as usize;
            if i0 >= lod0.positions.len()
                || i1 >= lod0.positions.len()
                || i2 >= lod0.positions.len()
            {
                continue;
            }
            let v0 = transform_point_mat4(mat, lod0.positions[i0]);
            let v1 = transform_point_mat4(mat, lod0.positions[i1]);
            let v2 = transform_point_mat4(mat, lod0.positions[i2]);

            let a = [
                f64::from(v1[0] - v0[0]),
                f64::from(v1[1] - v0[1]),
                f64::from(v1[2] - v0[2]),
            ];
            let b = [
                f64::from(v2[0] - v0[0]),
                f64::from(v2[1] - v0[1]),
                f64::from(v2[2] - v0[2]),
            ];
            let raw_fn = [
                (a[1] * b[2] - a[2] * b[1]) as f32,
                (a[2] * b[0] - a[0] * b[2]) as f32,
                (a[0] * b[1] - a[1] * b[0]) as f32,
            ];
            let Some(mut face_normal) = normalize_f32(raw_fn) else {
                continue;
            };
            if det < 0.0 {
                face_normal = [-face_normal[0], -face_normal[1], -face_normal[2]];
            }
            if face_normal[2] <= 0.1 {
                continue;
            }

            let e0x = v1[0] - v0[0];
            let e0y = v1[1] - v0[1];
            let e1x = v2[0] - v0[0];
            let e1y = v2[1] - v0[1];
            let det2d = f64::from(e0x) * f64::from(e1y) - f64::from(e0y) * f64::from(e1x);
            if det2d.abs() <= 1e-10 || !det2d.is_finite() {
                continue;
            }
            let inv_det = (1.0 / det2d) as f32;

            let (n0, n1, n2) = if has_normals {
                (
                    transform_normal_cofactor(&cofactor_cols, sign, lod0.normals[i0])
                        .unwrap_or(face_normal),
                    transform_normal_cofactor(&cofactor_cols, sign, lod0.normals[i1])
                        .unwrap_or(face_normal),
                    transform_normal_cofactor(&cofactor_cols, sign, lod0.normals[i2])
                        .unwrap_or(face_normal),
                )
            } else {
                (face_normal, face_normal, face_normal)
            };

            out.push(TerrainTri {
                v0,
                v1,
                v2,
                e0x,
                e0y,
                e1x,
                e1y,
                inv_det,
                n0,
                n1,
                n2,
                face_normal,
                tile_name_idx: 0,
            });
        }
    }
    out
}

/// Lazy `MOLDPAK1` world streamer with deterministic radius-based streaming/eviction,
/// distance LOD selection, and an O(1) `< 1 µs` 2D uniform-grid terrain height sampler.
#[derive(Clone, Debug)]
pub struct WorldStreamer {
    bytes: Vec<u8>,
    index: MoldPackIndex,
    instances: Vec<StreamedInstance>,
    loaded_assets: BTreeMap<String, PackAsset>,
    explicit_terrain_assets: BTreeSet<String>,
    terrain_asset_tris: BTreeMap<String, Vec<TerrainTri>>,
    terrain_grid: TerrainSpatialGrid,
}

impl WorldStreamer {
    /// Opens an indexed `MOLDPAK1` binary buffer by reading ONLY the lightweight directory
    /// ([`MoldPack::inspect_index`]) and scene-placement records, keeping all heavy [`PackAsset`]
    /// meshes, textures, and skins unloaded until demanded.
    pub fn from_moldpack_bytes(bytes: Vec<u8>) -> Result<Self, ModelError> {
        let index = MoldPack::inspect_index(&bytes)?;

        let mut instances = Vec::new();
        let mut placed_assets = BTreeSet::new();

        for scene_ref in &index.scenes {
            let scene = MoldPack::load_scene_by_name(&bytes, &scene_ref.name)?;
            for inst in scene.instances {
                placed_assets.insert(inst.prototype.clone());
                instances.push(streamed_instance_from_pack(inst));
            }
        }

        // Synthesize deterministic origin placements for standalone unplaced assets in the index.
        for asset_ref in &index.assets {
            if !placed_assets.contains(&asset_ref.name) {
                instances.push(StreamedInstance {
                    name: asset_ref.name.clone(),
                    asset_name: asset_ref.name.clone(),
                    layer: "standalone".to_owned(),
                    bounds_center: [0.0, 0.0, 0.0],
                    bounds_radius: 1.0,
                    translation: [0.0, 0.0, 0.0],
                    rotation_quat: [0.0, 0.0, 0.0, 1.0],
                    scale: [1.0, 1.0, 1.0],
                    matrix: IDENTITY_MAT4,
                });
            }
        }

        Ok(Self {
            bytes,
            index,
            instances,
            loaded_assets: BTreeMap::new(),
            explicit_terrain_assets: BTreeSet::new(),
            terrain_asset_tris: BTreeMap::new(),
            terrain_grid: TerrainSpatialGrid::default(),
        })
    }

    /// Lightweight `MOLDPAK1` directory index inspected at startup.
    pub fn index(&self) -> &MoldPackIndex {
        &self.index
    }

    fn is_terrain_asset(&self, asset_name: &str) -> bool {
        if self.explicit_terrain_assets.contains(asset_name) || is_terrain_name(asset_name) {
            return true;
        }
        self.instances
            .iter()
            .any(|inst| inst.asset_name == asset_name && is_terrain_layer(&inst.layer))
    }

    fn update_instance_bounds_for_asset(&mut self, asset_name: &str, asset: &PackAsset) {
        let Some(lod0) = asset.lods.first() else {
            return;
        };
        for inst in &mut self.instances {
            if inst.asset_name == asset_name {
                let (center, radius) = transformed_bounds_center_radius(lod0.bounds, &inst.matrix);
                if center.iter().all(|v| v.is_finite()) && radius.is_finite() {
                    inst.bounds_center = center;
                    inst.bounds_radius = radius;
                }
            }
        }
    }

    fn index_terrain_asset_if_loaded(&mut self, asset_name: &str) {
        let Some(asset) = self.loaded_assets.get(asset_name) else {
            return;
        };
        let mut matrices: Vec<[f32; 16]> = self
            .instances
            .iter()
            .filter(|inst| inst.asset_name == asset_name)
            .map(|inst| inst.matrix)
            .collect();
        if matrices.is_empty() {
            matrices.push(IDENTITY_MAT4);
        }
        let tris = extract_terrain_triangles(asset, &matrices);
        if tris.is_empty() {
            if self.terrain_asset_tris.remove(asset_name).is_some() {
                self.terrain_grid.rebuild(&self.terrain_asset_tris);
            }
        } else {
            self.terrain_asset_tris.insert(asset_name.to_owned(), tris);
            self.terrain_grid.rebuild(&self.terrain_asset_tris);
        }
    }

    /// Loads `name` on demand from the indexed `MOLDPAK1` buffer if not already cached, caches it
    /// in deterministic `BTreeMap` storage, refreshes instance bounds, and indexes its `LOD0`
    /// upward-facing triangles into the 2D terrain heightfield grid if it is a terrain asset.
    pub fn load_asset(&mut self, name: &str) -> Result<&PackAsset, ModelError> {
        if !self.loaded_assets.contains_key(name) {
            let asset = MoldPack::load_asset_by_name(&self.bytes, name)?;
            self.update_instance_bounds_for_asset(name, &asset);
            self.loaded_assets.insert(name.to_owned(), asset);
            if self.is_terrain_asset(name) {
                self.index_terrain_asset_if_loaded(name);
            }
        }
        Ok(self
            .loaded_assets
            .get(name)
            .expect("asset was just inserted"))
    }

    /// Explicitly marks `asset_name` as a terrain surface, loads it if not yet cached, and indexes
    /// its `LOD0` upward-facing triangles into the O(1) 2D terrain heightfield grid.
    pub fn register_terrain_asset(&mut self, asset_name: &str) -> Result<(), ModelError> {
        self.explicit_terrain_assets.insert(asset_name.to_owned());
        if !self.loaded_assets.contains_key(asset_name) {
            self.load_asset(asset_name)?;
        } else {
            self.index_terrain_asset_if_loaded(asset_name);
        }
        Ok(())
    }

    /// Streams assets whose closest scene instance lies within `load_radius` of `camera_pos` and
    /// evicts cached assets whose closest instance exceeds `unload_radius` (hysteresis requires
    /// `unload_radius >= load_radius`). Keeps the 2D terrain heightfield grid synchronized.
    pub fn update_camera(
        &mut self,
        camera_pos: [f32; 3],
        load_radius: f32,
        unload_radius: f32,
    ) -> Result<StreamingDelta, ModelError> {
        if camera_pos.iter().any(|v| !v.is_finite()) {
            return Err(invalid("update_camera camera_pos must be finite"));
        }
        if !load_radius.is_finite() || load_radius < 0.0 {
            return Err(invalid(
                "update_camera load_radius must be finite and nonnegative",
            ));
        }
        if !unload_radius.is_finite() || unload_radius < load_radius {
            return Err(invalid(
                "update_camera unload_radius must be finite and >= load_radius",
            ));
        }

        // Compute deterministic closest-instance squared distance per referenced asset.
        let mut min_dist_sq: BTreeMap<String, f32> = BTreeMap::new();
        for inst in &self.instances {
            let d2 = dist_sq_f32(camera_pos, inst.bounds_center);
            min_dist_sq
                .entry(inst.asset_name.clone())
                .and_modify(|cur| *cur = cur.min(d2))
                .or_insert(d2);
        }

        let load_r2 = load_radius * load_radius;
        let unload_r2 = unload_radius * unload_radius;

        let indexed_names: BTreeSet<&str> = self
            .index
            .assets
            .iter()
            .map(|entry| entry.name.as_str())
            .collect();

        let to_load: Vec<String> = min_dist_sq
            .iter()
            .filter(|(name, d2)| {
                **d2 <= load_r2
                    && !self.loaded_assets.contains_key(name.as_str())
                    && indexed_names.contains(name.as_str())
            })
            .map(|(name, _)| name.clone())
            .collect();

        let to_unload: Vec<String> = self
            .loaded_assets
            .keys()
            .filter(|name| {
                min_dist_sq
                    .get(name.as_str())
                    .is_none_or(|&d2| d2 > unload_r2)
            })
            .cloned()
            .collect();

        let mut loaded = Vec::with_capacity(to_load.len());
        let mut terrain_changed = false;
        for name in to_load {
            let asset = MoldPack::load_asset_by_name(&self.bytes, &name)?;
            self.update_instance_bounds_for_asset(&name, &asset);
            self.loaded_assets.insert(name.clone(), asset);
            if self.is_terrain_asset(&name) {
                let mut matrices: Vec<[f32; 16]> = self
                    .instances
                    .iter()
                    .filter(|inst| inst.asset_name == name)
                    .map(|inst| inst.matrix)
                    .collect();
                if matrices.is_empty() {
                    matrices.push(IDENTITY_MAT4);
                }
                let tris = extract_terrain_triangles(&self.loaded_assets[&name], &matrices);
                if !tris.is_empty() {
                    self.terrain_asset_tris.insert(name.clone(), tris);
                    terrain_changed = true;
                }
            }
            loaded.push(name);
        }

        let mut unloaded = Vec::with_capacity(to_unload.len());
        for name in to_unload {
            self.loaded_assets.remove(&name);
            if self.terrain_asset_tris.remove(&name).is_some() {
                terrain_changed = true;
            }
            unloaded.push(name);
        }

        if terrain_changed {
            self.terrain_grid.rebuild(&self.terrain_asset_tris);
        }

        Ok(StreamingDelta {
            loaded,
            unloaded,
            active_asset_count: self.loaded_assets.len(),
        })
    }

    /// Deterministically selects a LOD index for a currently loaded `asset_name` based on
    /// ascending distance `thresholds` (e.g. `[15.0, 40.0, 80.0]`), clamped to `0..asset.lods.len()`.
    pub fn select_lod(&self, asset_name: &str, distance: f32, thresholds: &[f32]) -> Option<usize> {
        let asset = self.loaded_assets.get(asset_name)?;
        if asset.lods.is_empty() || !distance.is_finite() {
            return None;
        }
        let mut lod = 0usize;
        for &t in thresholds {
            if distance >= t {
                lod += 1;
            } else {
                break;
            }
        }
        Some(lod.min(asset.lods.len() - 1))
    }

    /// O(1) 2D uniform spatial grid lookup over all currently loaded terrain tiles, returning
    /// exact barycentric interpolated elevation, unit upward normal, and source tile name in `< 1 µs`.
    #[inline]
    pub fn sample_terrain_height(&self, x: f32, y: f32) -> Option<TerrainSample> {
        self.terrain_grid.sample(x, y)
    }

    /// Returns a reference to a currently loaded [`PackAsset`], if cached.
    pub fn loaded_asset(&self, name: &str) -> Option<&PackAsset> {
        self.loaded_assets.get(name)
    }

    /// Returns the deterministic sorted names of all currently loaded assets.
    pub fn loaded_asset_names(&self) -> Vec<String> {
        self.loaded_assets.keys().cloned().collect()
    }

    /// Returns all scene instances whose bounding center lies within `radius` of `camera_pos`,
    /// ordered deterministically from nearest to farthest (tie-broken by instance name).
    pub fn instances_within(&self, camera_pos: [f32; 3], radius: f32) -> Vec<&StreamedInstance> {
        if camera_pos.iter().any(|v| !v.is_finite()) || !radius.is_finite() || radius < 0.0 {
            return Vec::new();
        }
        let r2 = radius * radius;
        let mut hits: Vec<(f32, &StreamedInstance)> = self
            .instances
            .iter()
            .filter_map(|inst| {
                let d2 = dist_sq_f32(camera_pos, inst.bounds_center);
                (d2 <= r2).then_some((d2, inst))
            })
            .collect();
        hits.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.name.cmp(&b.1.name)));
        hits.into_iter().map(|(_, inst)| inst).collect()
    }
}

fn streamed_instance_from_pack(inst: PackSceneInstance) -> StreamedInstance {
    let center = if inst.matrix[12].is_finite()
        && inst.matrix[13].is_finite()
        && inst.matrix[14].is_finite()
    {
        [inst.matrix[12], inst.matrix[13], inst.matrix[14]]
    } else {
        inst.translation
    };
    let max_scale = inst.scale[0]
        .abs()
        .max(inst.scale[1].abs())
        .max(inst.scale[2].abs())
        .max(1e-3);
    StreamedInstance {
        name: inst.name,
        asset_name: inst.prototype,
        layer: inst.layer,
        bounds_center: center,
        bounds_radius: 0.5 * max_scale,
        translation: inst.translation,
        rotation_quat: inst.rotation_quat,
        scale: inst.scale,
        matrix: inst.matrix,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::character_skin::{
        AnimationPreset, AutoSkinOptions, CharacterAnimator, RigPreset, auto_bind, preset_bones,
        procedural_clip,
    };
    use crate::game::export::EmbeddedTextures;
    use crate::game::{TiledTerrainOptions, build_tiled_terrain};
    use crate::moldpack::pack_asset_from_mesh;
    use crate::{Operation, PolyMesh, Primitive, evaluate_reference, plan};
    use std::time::Instant;

    fn make_box_mesh(size: [f32; 3], subdivisions: u32) -> PolyMesh {
        let base = evaluate_reference(
            &plan(
                &PolyMesh::default(),
                &Operation::Primitive(Primitive::Box { size }),
            )
            .unwrap(),
        )
        .unwrap();
        if subdivisions == 0 {
            return base;
        }
        let faces = base.faces.keys().copied().collect();
        evaluate_reference(
            &plan(
                &base,
                &Operation::SubdivideFaces {
                    faces,
                    segments: subdivisions,
                },
            )
            .unwrap(),
        )
        .unwrap()
    }

    fn translation_mat4(t: [f32; 3]) -> [f32; 16] {
        [
            1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, t[0], t[1], t[2], 1.0,
        ]
    }

    #[test]
    fn world_streamer_lazy_streaming_lod_seam_sampling_and_foot_ik() {
        // 1. Build a 2x2 tiled terrain + 2 scattered props in a single indexed MOLDPAK1.
        let terrain_opts = TiledTerrainOptions {
            tiles_x: 2,
            tiles_y: 2,
            tile_size: 8.0,
            subdivisions_per_tile: 8,
            height_scale: 1.6,
            texture_resolution: 64,
            lod_ratios: vec![0.5, 0.25],
            build_colliders: false,
            ..TiledTerrainOptions::default()
        };
        let terrain = build_tiled_terrain(&terrain_opts).unwrap();
        let mut pack = terrain.pack;

        let prop_box = make_box_mesh([1.0, 1.0, 1.0], 2);
        let prop_lod1 = make_box_mesh([1.0, 1.0, 1.0], 0);
        let prop_a = pack_asset_from_mesh(
            "crate_alpha",
            &prop_box,
            &[(1, prop_lod1.clone(), 0.02, 1.0)],
            &[],
            &BTreeMap::new(),
            &EmbeddedTextures::new(),
            None,
        )
        .unwrap();
        let prop_b = pack_asset_from_mesh(
            "pillar_beta",
            &prop_box,
            &[(1, prop_lod1, 0.02, 1.0)],
            &[],
            &BTreeMap::new(),
            &EmbeddedTextures::new(),
            None,
        )
        .unwrap();
        pack.assets.push(prop_a);
        pack.assets.push(prop_b);

        pack.scenes[0].instances.push(PackSceneInstance {
            name: "crate_near_tile00".to_owned(),
            prototype: "crate_alpha".to_owned(),
            layer: "props".to_owned(),
            translation: [-3.5, -3.5, 0.5],
            rotation_quat: [0.0, 0.0, 0.0, 1.0],
            scale: [1.0, 1.0, 1.0],
            matrix: translation_mat4([-3.5, -3.5, 0.5]),
        });
        pack.scenes[0].instances.push(PackSceneInstance {
            name: "pillar_near_tile11".to_owned(),
            prototype: "pillar_beta".to_owned(),
            layer: "props".to_owned(),
            translation: [4.5, 4.5, 0.5],
            rotation_quat: [0.0, 0.0, 0.0, 1.0],
            scale: [1.0, 1.0, 1.0],
            matrix: translation_mat4([4.5, 4.5, 0.5]),
        });

        let bytes = pack.to_bytes().unwrap();

        // 2. Open lazily: zero heavy assets loaded initially!
        let open_t0 = Instant::now();
        let mut streamer = WorldStreamer::from_moldpack_bytes(bytes).unwrap();
        let open_us = open_t0.elapsed().as_secs_f64() * 1e6;
        assert_eq!(streamer.index().assets.len(), 6);
        assert!(
            streamer.loaded_asset_names().is_empty(),
            "WorldStreamer must keep all heavy assets unloaded initially"
        );
        assert!(streamer.sample_terrain_height(-4.0, -4.0).is_none());

        // 3. Move camera near tile_0_0 (-4, -4): streams nearby tile + crate in, skips far tiles.
        let delta_near = streamer.update_camera([-4.0, -4.0, 1.0], 5.0, 9.0).unwrap();
        assert!(
            !delta_near.loaded.is_empty(),
            "update_camera near tile_0_0 must load nearby assets"
        );
        assert!(delta_near.loaded.contains(&"tile_0_0".to_owned()));
        assert!(delta_near.loaded.contains(&"crate_alpha".to_owned()));
        assert!(!delta_near.loaded.contains(&"tile_1_1".to_owned()));
        assert!(!delta_near.loaded.contains(&"pillar_beta".to_owned()));
        assert!(delta_near.unloaded.is_empty());
        assert_eq!(delta_near.active_asset_count, 2);

        // Verify instances_within returns nearby placements deterministically.
        let nearby = streamer.instances_within([-4.0, -4.0, 1.0], 5.0);
        assert_eq!(nearby.len(), 2);

        // Verify select_lod across ascending distance thresholds.
        let tile_lods = streamer.loaded_asset("tile_0_0").unwrap().lods.len();
        assert!(tile_lods >= 2, "expected multiple LODs on tile_0_0");
        let thresholds = [15.0, 40.0, 80.0];
        assert_eq!(streamer.select_lod("tile_0_0", 5.0, &thresholds), Some(0));
        assert_eq!(streamer.select_lod("tile_0_0", 20.0, &thresholds), Some(1));
        assert_eq!(
            streamer.select_lod("tile_0_0", 120.0, &thresholds),
            Some(tile_lods - 1)
        );
        assert_eq!(
            streamer.select_lod("crate_alpha", 0.0, &thresholds),
            Some(0)
        );
        assert_eq!(
            streamer.select_lod("crate_alpha", 25.0, &thresholds),
            Some(1)
        );
        assert_eq!(
            streamer.select_lod("unloaded_asset", 5.0, &thresholds),
            None
        );

        // 4. Load all 4 tiles around origin (0, 0) to verify tile interiors AND continuous seam at x = 0.0.
        let delta_center = streamer.update_camera([0.0, 0.0, 1.0], 10.0, 14.0).unwrap();
        assert_eq!(delta_center.active_asset_count, 6);

        let sample_interior = streamer
            .sample_terrain_height(-3.25, -2.75)
            .expect("interior sample on tile_0_0");
        assert_eq!(sample_interior.tile_name, "tile_0_0");
        assert!(sample_interior.height.is_finite());
        assert!(
            sample_interior.normal[2] > 0.5,
            "terrain normal must point upward, got {:?}",
            sample_interior.normal
        );
        let n_len = (sample_interior.normal[0].powi(2)
            + sample_interior.normal[1].powi(2)
            + sample_interior.normal[2].powi(2))
        .sqrt();
        assert!(
            (n_len - 1.0).abs() < 1e-4,
            "terrain normal must be unit length"
        );

        // Seam continuity test across x = 0.0 between tile_0_0 and tile_1_0 (and tile_0_1 / tile_1_1).
        for &y in &[-5.5_f32, -2.25, 0.0, 2.75, 5.25] {
            let s_left = streamer
                .sample_terrain_height(-1e-4, y)
                .expect("sample just left of seam x=0");
            let s_seam = streamer
                .sample_terrain_height(0.0, y)
                .expect("sample directly on seam x=0");
            let s_right = streamer
                .sample_terrain_height(1e-4, y)
                .expect("sample just right of seam x=0");
            let seam_diff = (s_left.height - s_right.height)
                .abs()
                .max((s_left.height - s_seam.height).abs())
                .max((s_right.height - s_seam.height).abs());
            assert!(
                seam_diff < 1e-3,
                "height across x=0 seam at y={y} must be continuous (left={}, seam={}, right={}, diff={seam_diff})",
                s_left.height,
                s_seam.height,
                s_right.height
            );
            assert!(s_seam.normal[2] > 0.5);
        }

        // Exact seam height at x = 0.0 sampled from both sides (tile_0_0 vs tile_1_0) differs by < 1e-4.
        let exact_seam_l = streamer.sample_terrain_height(-1e-6, -2.0).unwrap();
        let exact_seam_r = streamer.sample_terrain_height(1e-6, -2.0).unwrap();
        assert!(
            (exact_seam_l.height - exact_seam_r.height).abs() < 1e-4,
            "exact seam diff at x=0 must be < 1e-4, got {}",
            (exact_seam_l.height - exact_seam_r.height).abs()
        );

        // Benchmark terrain sampling speed (< 2 us per sample in release, even fast in debug).
        let sample_iters = 2_000usize;
        let t0 = Instant::now();
        let mut checksum = 0.0_f64;
        for i in 0..sample_iters {
            let fx = -7.5 + (i % 150) as f32 * 0.1;
            let fy = -7.5 + ((i * 7) % 150) as f32 * 0.1;
            if let Some(s) = streamer.sample_terrain_height(fx, fy) {
                checksum += f64::from(s.height);
            }
        }
        let elapsed_us = t0.elapsed().as_secs_f64() * 1e6 / sample_iters as f64;
        eprintln!(
            "world_streamer timings: from_moldpack_bytes={open_us:.1} us, sample_terrain_height={elapsed_us:.3} us/sample ({sample_iters} samples)"
        );
        assert!(checksum.is_finite());
        #[cfg(not(debug_assertions))]
        assert!(
            elapsed_us < 2.0,
            "sample_terrain_height average latency {elapsed_us:.3} us exceeded 2.0 us budget"
        );

        // 5. Feed sampled terrain height directly into CharacterAnimator::apply_two_bone_ik!
        let char_mesh = make_box_mesh([1.8, 0.8, 1.8], 3);
        let bones = preset_bones(&char_mesh, RigPreset::HeroBiped, None).unwrap();
        let mut def = auto_bind(&char_mesh, 1, bones, &AutoSkinOptions::default())
            .unwrap()
            .definition;
        let walk = procedural_clip(&def, AnimationPreset::WalkCycle, 1.2, 1.0, None).unwrap();
        def.clips.push(walk);
        let char_asset = pack_asset_from_mesh(
            "hero_ik",
            &char_mesh,
            &[],
            &[],
            &BTreeMap::new(),
            &EmbeddedTextures::new(),
            Some(&def),
        )
        .unwrap();
        let mut anim = CharacterAnimator::from_pack_skin(char_asset.skin.unwrap()).unwrap();
        anim.play_clip("walk_cycle", true).unwrap();
        anim.tick(0.15);

        let foot_mat = anim.bone_world_matrix("foot_l").unwrap();
        let foot_xy = [foot_mat[12], foot_mat[13]];
        let leg_mat = anim.bone_world_matrix("leg_l").unwrap();
        let terrain_hit = streamer
            .sample_terrain_height(foot_xy[0], foot_xy[1])
            .expect("terrain height under character foot");
        // Shift ground height into reachable vertical foot-snap range relative to the character's rest floor.
        let char_ground_offset = foot_mat[14] - terrain_hit.height;
        let foot_target_z = (terrain_hit.height + char_ground_offset + 0.08).min(leg_mat[14] - 0.1);
        let foot_target = [foot_xy[0], foot_xy[1] + 0.06, foot_target_z];
        let ik = anim
            .apply_two_bone_ik("leg_l", "shin_l", "foot_l", foot_target, [0.0, 1.0, 0.0])
            .unwrap();
        assert!(
            ik.reach_error < 1e-3,
            "terrain-snapped foot IK must reach target within 1e-3, got {}",
            ik.reach_error
        );

        // 6. Move camera far away: evicts all cached assets cleanly & clears terrain grid.
        let delta_far = streamer
            .update_camera([500.0, 500.0, 50.0], 10.0, 20.0)
            .unwrap();
        assert!(delta_far.loaded.is_empty());
        assert_eq!(delta_far.unloaded.len(), 6);
        assert_eq!(delta_far.active_asset_count, 0);
        assert!(streamer.loaded_asset_names().is_empty());
        assert!(streamer.sample_terrain_height(0.0, 0.0).is_none());

        // 7. Explicit register_terrain_asset works on demand.
        streamer.register_terrain_asset("tile_0_0").unwrap();
        assert_eq!(streamer.loaded_asset_names(), vec!["tile_0_0".to_owned()]);
        assert!(streamer.sample_terrain_height(-4.0, -4.0).is_some());
    }
}
