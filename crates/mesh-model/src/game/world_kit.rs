//! Seam-matched `N × M` tiled streaming terrain and grid-snapping 1-draw-call modular level kit.

use crate::game::derived::{LodMethod, LodOptions, simplify_with_options};
use crate::game::export::{self, EmbeddedTextures, Material};
use crate::game::synth::{
    MaterialPreset, MaterialSynthOptions, TopCoatKind, apply_synthesized_maps_to_material,
    synthesize_pbr_material,
};
use crate::game::uv::{SmartUvOptions, smart_unwrap_and_pack};
use crate::moldpack::{
    MoldPack, PackAsset, PackMesh, PackScene, PackSceneInstance, pack_asset_from_mesh,
};
use crate::vcolor::{CarveKind, VertexColorMode};
use crate::{
    FaceId, FaceShading, ModelError, PolyMesh, VertexId, add_face, add_vertex, cross, dot, invalid,
    rebuild_edges, sub, validate,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::{PI, TAU};

// ---------------------------------------------------------------------------
// 1. Seam-Matched N × M Tiled Streaming World Terrain
// ---------------------------------------------------------------------------

/// Configuration for [`build_tiled_terrain`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct TiledTerrainOptions {
    pub tiles_x: u32,
    pub tiles_y: u32,
    pub tile_size: f32,
    pub subdivisions_per_tile: u32,
    pub height_scale: f32,
    pub seed: u64,
    pub origin: [f32; 3],
    pub carve_kind: Option<CarveKind>,
    pub path_points: Vec<[f32; 2]>,
    pub path_width: f32,
    pub path_depth: f32,
    pub path_bank_slope: f32,
    pub vertex_color_mode: Option<VertexColorMode>,
    pub material_preset: MaterialPreset,
    pub top_coat: Option<TopCoatKind>,
    pub texture_resolution: u32,
    pub lod_ratios: Vec<f32>,
    pub build_colliders: bool,
    pub scene_name: String,
}

impl Default for TiledTerrainOptions {
    fn default() -> Self {
        Self {
            tiles_x: 2,
            tiles_y: 2,
            tile_size: 8.0,
            subdivisions_per_tile: 8,
            height_scale: 1.6,
            seed: 42,
            origin: [0.0, 0.0, 0.0],
            carve_kind: None,
            path_points: Vec::new(),
            path_width: 2.0,
            path_depth: 0.85,
            path_bank_slope: 0.75,
            vertex_color_mode: Some(VertexColorMode::TerrainSplat),
            material_preset: MaterialPreset::WeatheredStone,
            top_coat: None,
            texture_resolution: 128,
            lod_ratios: vec![0.5],
            build_colliders: true,
            scene_name: "tiled_terrain".to_owned(),
        }
    }
}

/// Single seam-matched streaming chunk produced by [`build_tiled_terrain`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TerrainTile {
    pub name: String,
    pub tx: u32,
    pub ty: u32,
    pub world_origin: [f32; 3],
    pub mesh: PolyMesh,
    pub border_normals_matched: bool,
}

/// Complete output of [`build_tiled_terrain`]: tiles, shared PBR textures, streaming `MoldPack`,
/// stitched preview mesh, and border continuity diagnostics.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TiledTerrainOutput {
    pub tiles: Vec<TerrainTile>,
    pub material: Material,
    pub embedded_textures: EmbeddedTextures,
    pub pack: MoldPack,
    pub combined_preview_mesh: PolyMesh,
    pub total_vertices: usize,
    pub total_triangles: usize,
    pub max_seam_pos_error: f32,
    pub max_seam_color_error: f32,
}

// ---------------------------------------------------------------------------
// 2. Grid-Snapping Modular 1-Draw-Call Level Kit
// ---------------------------------------------------------------------------

/// Architectural piece archetype supported by [`build_modular_kit`].
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum ModularPieceKind {
    Wall,
    Archway,
    Doorway,
    Corner,
    FloorTile,
    Pillar,
    Stairs,
}

impl ModularPieceKind {
    /// Deterministic canonical list of all 7 modular kit pieces.
    pub fn all() -> Vec<Self> {
        vec![
            Self::Wall,
            Self::Archway,
            Self::Doorway,
            Self::Corner,
            Self::FloorTile,
            Self::Pillar,
            Self::Stairs,
        ]
    }

    /// Lower-snake-case identifier for this piece kind.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Wall => "wall",
            Self::Archway => "archway",
            Self::Doorway => "doorway",
            Self::Corner => "corner",
            Self::FloorTile => "floor_tile",
            Self::Pillar => "pillar",
            Self::Stairs => "stairs",
        }
    }
}

/// Configuration for [`build_modular_kit`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct ModularKitOptions {
    pub grid_size: f32,
    pub wall_height: f32,
    pub wall_thickness: f32,
    pub pieces: Vec<ModularPieceKind>,
    pub material_preset: MaterialPreset,
    pub top_coat: Option<TopCoatKind>,
    pub top_coat_amount: f32,
    pub texture_resolution: u32,
    pub material_name: String,
    pub scene_name: String,
}

impl Default for ModularKitOptions {
    fn default() -> Self {
        Self {
            grid_size: 2.0,
            wall_height: 3.0,
            wall_thickness: 0.35,
            pieces: ModularPieceKind::all(),
            material_preset: MaterialPreset::WeatheredStone,
            top_coat: Some(TopCoatKind::Moss),
            top_coat_amount: 0.35,
            texture_resolution: 128,
            material_name: "modular_kit_trim".to_owned(),
            scene_name: "modular_kit_layout".to_owned(),
        }
    }
}

/// Single grid-snapping watertight modular level piece on shared material slot `0`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModularPiece {
    pub kind: ModularPieceKind,
    pub name: String,
    pub mesh: PolyMesh,
    pub bounds_min: [f32; 3],
    pub bounds_max: [f32; 3],
}

/// Complete output of [`build_modular_kit`]: individual modular pieces, shared trim-sheet PBR
/// material + 4 PNGs, indexed `MoldPack`, non-intersecting showcase mesh, and 1-draw-call `.glb`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModularKitOutput {
    pub pieces: Vec<ModularPiece>,
    pub material: Material,
    pub embedded_textures: EmbeddedTextures,
    pub pack: MoldPack,
    pub showcase_mesh: PolyMesh,
    pub single_draw_call_glb: Vec<u8>,
}

// ---------------------------------------------------------------------------
// Shared Math & Deterministic Noise Helpers
// ---------------------------------------------------------------------------

#[inline]
fn fade(t: f64) -> f64 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

#[inline]
fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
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
fn splitmix64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

#[inline]
fn hash2_f64(ix: i32, iy: i32, seed: u64) -> f64 {
    let k = (ix as i64 as u64).wrapping_mul(0x9E37_79B1_85EB_CA87)
        ^ (iy as i64 as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F)
        ^ seed;
    let h = splitmix64(k);
    ((h >> 11) as f64) / ((1u64 << 53) as f64)
}

#[inline]
fn value_noise2(x: f64, y: f64, seed: u64) -> f64 {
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

fn terrain_fbm(wx: f64, wy: f64, freq_scale: f64, seed: u64) -> f64 {
    let mut sum = 0.0_f64;
    let mut amp = 0.5_f64;
    let mut norm = 0.0_f64;
    let mut freq = freq_scale;
    for oct in 0..4u64 {
        let oct_seed = splitmix64(seed ^ oct.wrapping_mul(0xD6E8_FEB8_6659_FD93));
        sum += amp * value_noise2(wx * freq, wy * freq, oct_seed);
        norm += amp;
        freq *= 2.03;
        amp *= 0.5;
    }
    let base = if norm > 0.0 { sum / norm } else { 0.5 };
    // Add a subtle broad ridge term so height relief reads clearly across tile borders.
    let ridge_seed = splitmix64(seed ^ 0xA5A5_5A5A_1234_5678);
    let ridge_raw = value_noise2(wx * freq_scale * 0.65, wy * freq_scale * 0.65, ridge_seed);
    let ridge = 1.0 - (2.0 * ridge_raw - 1.0).abs();
    (0.75 * base + 0.25 * ridge).clamp(0.0, 1.0)
}

#[inline]
fn normalize64(v: [f64; 3]) -> [f64; 3] {
    let len = dot(v, v).sqrt();
    if len.is_finite() && len > 1e-12 {
        [v[0] / len, v[1] / len, v[2] / len]
    } else {
        [0.0, 0.0, 1.0]
    }
}

fn point_to_segment_distance_2d(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> (f64, f64) {
    let abx = b[0] - a[0];
    let aby = b[1] - a[1];
    let len_sq = abx * abx + aby * aby;
    let t = if len_sq <= 1e-18 {
        0.0
    } else {
        (((p[0] - a[0]) * abx + (p[1] - a[1]) * aby) / len_sq).clamp(0.0, 1.0)
    };
    let qx = a[0] + t * abx;
    let qy = a[1] + t * aby;
    ((p[0] - qx).hypot(p[1] - qy), t)
}

/// Evaluate a smooth Catmull-Rom polyline through `points` (exact linear segment when len == 2).
fn sample_smooth_path(points: &[[f32; 2]]) -> Vec<[f64; 2]> {
    if points.len() <= 2 {
        return points
            .iter()
            .map(|p| [f64::from(p[0]), f64::from(p[1])])
            .collect();
    }
    const SUBSTEPS: usize = 8;
    let n = points.len();
    let mut out = Vec::with_capacity((n - 1) * SUBSTEPS + 1);
    let pt = |idx: isize| -> [f64; 2] {
        let clamped = idx.clamp(0, (n - 1) as isize) as usize;
        [f64::from(points[clamped][0]), f64::from(points[clamped][1])]
    };
    for seg in 0..(n - 1) {
        let p0 = pt(seg as isize - 1);
        let p1 = pt(seg as isize);
        let p2 = pt(seg as isize + 1);
        let p3 = pt(seg as isize + 2);
        for step in 0..SUBSTEPS {
            let t = step as f64 / SUBSTEPS as f64;
            let t2 = t * t;
            let t3 = t2 * t;
            let x = 0.5
                * ((2.0 * p1[0])
                    + (-p0[0] + p2[0]) * t
                    + (2.0 * p0[0] - 5.0 * p1[0] + 4.0 * p2[0] - p3[0]) * t2
                    + (-p0[0] + 3.0 * p1[0] - 3.0 * p2[0] + p3[0]) * t3);
            let y = 0.5
                * ((2.0 * p1[1])
                    + (-p0[1] + p2[1]) * t
                    + (2.0 * p0[1] - 5.0 * p1[1] + 4.0 * p2[1] - p3[1]) * t2
                    + (-p0[1] + 3.0 * p1[1] - 3.0 * p2[1] + p3[1]) * t3);
            out.push([x, y]);
        }
    }
    out.push(pt((n - 1) as isize));
    out
}

fn validate_label(name: &str, field: &str) -> Result<(), ModelError> {
    if name.is_empty() || name.chars().count() > 128 || name.chars().any(char::is_control) {
        return Err(invalid(format!(
            "{field} must be non-empty, <= 128 characters, and contain no control characters"
        )));
    }
    Ok(())
}

fn mesh_bounds(mesh: &PolyMesh) -> ([f32; 3], [f32; 3]) {
    let mut lo = [f32::INFINITY; 3];
    let mut hi = [f32::NEG_INFINITY; 3];
    for p in mesh.vertices.values() {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    if !lo[0].is_finite() {
        ([0.0; 3], [0.0; 3])
    } else {
        (lo, hi)
    }
}

fn trs_yaw_matrix(translation: [f32; 3], yaw_rad: f32, scale: [f32; 3]) -> ([f32; 4], [f32; 16]) {
    let (s, c) = yaw_rad.sin_cos();
    let (hs, hc) = (0.5 * yaw_rad).sin_cos();
    let quat = [0.0, 0.0, hs, hc];
    let mat = [
        c * scale[0],
        s * scale[0],
        0.0,
        0.0,
        -s * scale[1],
        c * scale[1],
        0.0,
        0.0,
        0.0,
        0.0,
        scale[2],
        0.0,
        translation[0],
        translation[1],
        translation[2],
        1.0,
    ];
    (quat, mat)
}

/// Build a flat `+Z`-facing reference surface covering UV `[0, 1]^2` for shared PBR texture synthesis.
fn build_reference_uv_quad(size: f32) -> Result<PolyMesh, ModelError> {
    let half = 0.5 * size.max(0.5);
    let mut m = PolyMesh::default();
    let v0 = add_vertex(&mut m, [-half, -half, 0.0])?;
    let v1 = add_vertex(&mut m, [half, -half, 0.0])?;
    let v2 = add_vertex(&mut m, [half, half, 0.0])?;
    let v3 = add_vertex(&mut m, [-half, half, 0.0])?;
    add_face(
        &mut m,
        vec![v0, v1, v2],
        vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0]],
        0,
    )?;
    add_face(
        &mut m,
        vec![v0, v2, v3],
        vec![[0.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
        0,
    )?;
    rebuild_edges(&mut m)?;
    validate(&m)?;
    Ok(m)
}

// ---------------------------------------------------------------------------
// 1. Tiled Streaming Terrain Implementation
// ---------------------------------------------------------------------------

fn validate_tiled_terrain_options(options: &TiledTerrainOptions) -> Result<(), ModelError> {
    if !(1..=16).contains(&options.tiles_x) || !(1..=16).contains(&options.tiles_y) {
        return Err(invalid("tiles_x and tiles_y must be in 1..=16"));
    }
    if !options.tile_size.is_finite() || options.tile_size <= 0.0 || options.tile_size > 1024.0 {
        return Err(invalid("tile_size must be finite and in (0.0, 1024.0]"));
    }
    if !(2..=64).contains(&options.subdivisions_per_tile) {
        return Err(invalid("subdivisions_per_tile must be in 2..=64"));
    }
    if !options.height_scale.is_finite()
        || options.height_scale < 0.0
        || options.height_scale > 1024.0
    {
        return Err(invalid("height_scale must be finite and in 0.0..=1024.0"));
    }
    if options.origin.iter().any(|v| !v.is_finite()) {
        return Err(invalid("origin coordinates must be finite"));
    }
    if options.path_points.len() > 64 {
        return Err(invalid("path_points supports at most 64 control points"));
    }
    if options.path_points.iter().flatten().any(|v| !v.is_finite()) {
        return Err(invalid("all path_points coordinates must be finite"));
    }
    if options.carve_kind.is_some() && options.path_points.len() < 2 {
        return Err(invalid(
            "carve_kind requires at least 2 path_points in world XY",
        ));
    }
    if !options.path_width.is_finite() || options.path_width <= 0.0 {
        return Err(invalid("path_width must be finite and > 0"));
    }
    if !options.path_depth.is_finite() {
        return Err(invalid("path_depth must be finite"));
    }
    if !options.path_bank_slope.is_finite() || options.path_bank_slope < 0.0 {
        return Err(invalid("path_bank_slope must be finite and >= 0"));
    }
    if !(64..=1024).contains(&options.texture_resolution) {
        return Err(invalid("texture_resolution must be in 64..=1024"));
    }
    if options.lod_ratios.len() > 8 {
        return Err(invalid("lod_ratios supports at most 8 LOD levels"));
    }
    for &ratio in &options.lod_ratios {
        if !ratio.is_finite() || !(0.05..1.0).contains(&ratio) {
            return Err(invalid("every lod_ratio must be finite and in 0.05..1.0"));
        }
    }
    validate_label(&options.scene_name, "scene_name")?;
    Ok(())
}

struct GlobalTerrainGrid {
    total_nx: usize,
    total_ny: usize,
    stride: usize,
    world_positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    colors: Option<Vec<[f32; 4]>>,
}

fn evaluate_global_terrain_grid(
    options: &TiledTerrainOptions,
) -> Result<GlobalTerrainGrid, ModelError> {
    let subdiv = options.subdivisions_per_tile as usize;
    let total_nx = options.tiles_x as usize * subdiv;
    let total_ny = options.tiles_y as usize * subdiv;
    let stride = total_nx + 1;
    let vert_count = stride * (total_ny + 1);

    let tile_size_f = f64::from(options.tile_size);
    let cell_size = tile_size_f / f64::from(options.subdivisions_per_tile);
    let min_x = f64::from(options.origin[0]) - 0.5 * f64::from(options.tiles_x) * tile_size_f;
    let min_y = f64::from(options.origin[1]) - 0.5 * f64::from(options.tiles_y) * tile_size_f;
    let base_z = f64::from(options.origin[2]);
    let height_scale = f64::from(options.height_scale);
    let freq_scale = 1.0 / (tile_size_f.max(1.0) * 0.85);

    let mut pos64 = Vec::with_capacity(vert_count);
    for gy in 0..=total_ny {
        let wy = min_y + (gy as f64) * cell_size;
        for gx in 0..=total_nx {
            let wx = min_x + (gx as f64) * cell_size;
            let h = if height_scale > 0.0 {
                base_z + height_scale * terrain_fbm(wx, wy, freq_scale, options.seed)
            } else {
                base_z
            };
            pos64.push([wx, wy, h]);
        }
    }

    // Apply shared continuous spline carving across the entire global grid.
    let mut path_masks = vec![0.0_f64; vert_count];
    if options.path_points.len() >= 2 {
        let curve = sample_smooth_path(&options.path_points);
        let curve_z: Vec<f64> = curve
            .iter()
            .map(|&[px, py]| {
                if height_scale > 0.0 {
                    base_z + height_scale * terrain_fbm(px, py, freq_scale, options.seed)
                } else {
                    base_z
                }
            })
            .collect();
        let mean_curve_z = curve_z.iter().sum::<f64>() / (curve_z.len().max(1) as f64);

        let r0 = 0.5 * f64::from(options.path_width);
        let bank_w = if options.path_bank_slope > 1e-6 {
            (f64::from(options.path_depth).abs().max(0.25) / f64::from(options.path_bank_slope))
                .clamp(0.1, (8.0 * r0).max(2.0))
        } else {
            0.0
        };
        let r1 = r0 + bank_w;
        let depth = f64::from(options.path_depth);

        for (idx, p) in pos64.iter_mut().enumerate() {
            let xy = [p[0], p[1]];
            let mut best_d = f64::INFINITY;
            let mut best_z_path = mean_curve_z;
            for (seg, win) in curve.windows(2).enumerate() {
                let (d, t) = point_to_segment_distance_2d(xy, win[0], win[1]);
                if d < best_d {
                    best_d = d;
                    best_z_path = curve_z[seg] + t * (curve_z[seg + 1] - curve_z[seg]);
                }
            }
            if best_d < r1 {
                let w = if best_d <= r0 || bank_w <= 0.0 {
                    1.0
                } else {
                    1.0 - smoothstep(r0, r1, best_d)
                };
                path_masks[idx] = w;
                if let Some(kind) = options.carve_kind {
                    let z_goal = match kind {
                        CarveKind::Road => best_z_path + depth,
                        CarveKind::River => best_z_path - depth.abs(),
                        CarveKind::Plateau => mean_curve_z,
                    };
                    p[2] += w * (z_goal - p[2]);
                }
            }
        }
    }

    let world_positions: Vec<[f32; 3]> = pos64
        .iter()
        .map(|p| [p[0] as f32, p[1] as f32, p[2] as f32])
        .collect();
    if world_positions.iter().flatten().any(|v| !v.is_finite()) {
        return Err(invalid("generated terrain coordinates exceed finite f32"));
    }

    // Compute exact global continuous area-weighted smooth vertex normals.
    let mut accum_normals = vec![[0.0_f64; 3]; vert_count];
    for gy in 0..total_ny {
        for gx in 0..total_nx {
            let a = gy * stride + gx;
            let b = a + 1;
            let c = a + stride + 1;
            let d = a + stride;
            for [i0, i1, i2] in [[a, b, c], [a, c, d]] {
                let p0 = world_positions[i0];
                let p1 = world_positions[i1];
                let p2 = world_positions[i2];
                let fn_v = cross(sub(p1, p0), sub(p2, p0));
                for vi in [i0, i1, i2] {
                    accum_normals[vi][0] += fn_v[0];
                    accum_normals[vi][1] += fn_v[1];
                    accum_normals[vi][2] += fn_v[2];
                }
            }
        }
    }
    let normals64: Vec<[f64; 3]> = accum_normals.into_iter().map(normalize64).collect();
    let normals: Vec<[f32; 3]> = normals64
        .iter()
        .map(|n| [n[0] as f32, n[1] as f32, n[2] as f32])
        .collect();

    // Compute global continuous COLOR_0 so adjacent tiles have 0.0 border color error.
    let colors = options.vertex_color_mode.map(|mode| {
        let mut min_z = f64::INFINITY;
        let mut max_z = f64::NEG_INFINITY;
        for p in &world_positions {
            let z = f64::from(p[2]);
            min_z = min_z.min(z);
            max_z = max_z.max(z);
        }
        let height_span = (max_z - min_z).max(1e-6);

        let mut out_colors = Vec::with_capacity(vert_count);
        for gy in 0..=total_ny {
            for gx in 0..=total_nx {
                let idx = gy * stride + gx;
                let p = world_positions[idx].map(f64::from);
                let n = normals64[idx];

                // Deterministic global 1-ring neighborhood for smooth AO & curvature across seams.
                let mut nb_sum = [0.0_f64; 3];
                let mut edge_len_sum = 0.0_f64;
                let mut nb_higher = 0.0_f64;
                let mut nb_count = 0usize;
                for (dx, dy) in [(-1isize, 0isize), (1, 0), (0, -1), (0, 1)] {
                    let nx_i = gx as isize + dx;
                    let ny_i = gy as isize + dy;
                    if nx_i >= 0
                        && nx_i <= total_nx as isize
                        && ny_i >= 0
                        && ny_i <= total_ny as isize
                    {
                        let nidx = ny_i as usize * stride + nx_i as usize;
                        let q = world_positions[nidx].map(f64::from);
                        let d = [q[0] - p[0], q[1] - p[1], q[2] - p[2]];
                        let len = dot(d, d).sqrt();
                        nb_sum[0] += q[0];
                        nb_sum[1] += q[1];
                        nb_sum[2] += q[2];
                        edge_len_sum += len;
                        if len > 1e-9 {
                            let elev = (q[2] - p[2]) / len;
                            nb_higher += elev.max(0.0);
                        }
                        nb_count += 1;
                    }
                }
                let inv_nb = 1.0 / (nb_count.max(1) as f64);
                let centroid = [nb_sum[0] * inv_nb, nb_sum[1] * inv_nb, nb_sum[2] * inv_nb];
                let mean_edge = edge_len_sum * inv_nb;
                let curv = if mean_edge > 1e-12 {
                    let raw = -dot(
                        [centroid[0] - p[0], centroid[1] - p[1], centroid[2] - p[2]],
                        n,
                    ) / mean_edge;
                    (0.5 + 0.5 * (raw * 1.5).tanh()).clamp(0.0, 1.0)
                } else {
                    0.5
                };
                let ao = (1.0 - 0.65 * (nb_higher * inv_nb)).clamp(0.25, 1.0);
                let h = ((p[2] - min_z) / height_span).clamp(0.0, 1.0);
                let n_z = n[2];

                let rgba = match mode {
                    VertexColorMode::AmbientOcclusion => [ao, ao, ao, 1.0],
                    VertexColorMode::Curvature => [curv, curv, curv, 1.0],
                    VertexColorMode::TerrainSplat => {
                        let rock = smoothstep(0.84, 0.60, n_z);
                        let snow = smoothstep(0.57, 0.77, h) * smoothstep(0.35, 0.70, n_z);
                        let grass = (1.0 - rock).max(0.0) * (1.0 - snow).max(0.0);
                        let pm = path_masks[idx];
                        let (mut r, mut g, mut b) = (grass, rock, snow);
                        if pm > 0.0 {
                            r = r * (1.0 - pm) + 0.15 * pm;
                            g = g * (1.0 - pm) + 0.85 * pm;
                            b *= 1.0 - pm;
                        }
                        let sum = r + g + b;
                        if sum > 1e-6 {
                            r /= sum;
                            g /= sum;
                            b /= sum;
                        } else {
                            r = 0.0;
                            g = 1.0;
                            b = 0.0;
                        }
                        [r, g, b, ao]
                    }
                    VertexColorMode::PackedUtility => [ao, curv, n_z.clamp(0.0, 1.0), h],
                };
                out_colors.push([
                    rgba[0].clamp(0.0, 1.0) as f32,
                    rgba[1].clamp(0.0, 1.0) as f32,
                    rgba[2].clamp(0.0, 1.0) as f32,
                    rgba[3].clamp(0.0, 1.0) as f32,
                ]);
            }
        }
        out_colors
    });

    Ok(GlobalTerrainGrid {
        total_nx,
        total_ny,
        stride,
        world_positions,
        normals,
        colors,
    })
}

fn build_tile_mesh(
    grid: &GlobalTerrainGrid,
    tx: u32,
    ty: u32,
    sub: usize,
    world_origin: [f32; 3],
) -> Result<(PolyMesh, Vec<VertexId>), ModelError> {
    let tile_stride = sub + 1;
    let mut mesh = PolyMesh::default();
    let mut vids = Vec::with_capacity(tile_stride * tile_stride);
    let gx0 = tx as usize * sub;
    let gy0 = ty as usize * sub;

    for ly in 0..=sub {
        let gy = gy0 + ly;
        for lx in 0..=sub {
            let gx = gx0 + lx;
            let wp = grid.world_positions[gy * grid.stride + gx];
            let local = [
                wp[0] - world_origin[0],
                wp[1] - world_origin[1],
                wp[2] - world_origin[2],
            ];
            vids.push(add_vertex(&mut mesh, local)?);
        }
    }

    let inv_sub = 1.0 / (sub as f32);
    for ly in 0..sub {
        for lx in 0..sub {
            let a = ly * tile_stride + lx;
            let b = a + 1;
            let c = a + tile_stride + 1;
            let d = a + tile_stride;
            let uv_of = |i: usize| -> [f32; 2] {
                [
                    (i % tile_stride) as f32 * inv_sub,
                    (i / tile_stride) as f32 * inv_sub,
                ]
            };
            let color_of = |i: usize| -> Option<[f32; 4]> {
                grid.colors.as_ref().map(|cols| {
                    let g_idx = (gy0 + i / tile_stride) * grid.stride + (gx0 + i % tile_stride);
                    cols[g_idx]
                })
            };

            for tri in [[a, b, c], [a, c, d]] {
                let fid = add_face(
                    &mut mesh,
                    tri.map(|i| vids[i]).to_vec(),
                    tri.map(uv_of).to_vec(),
                    0,
                )?;
                if let Some(f) = mesh.faces.get_mut(&fid) {
                    f.shading = FaceShading::Smooth;
                }
                if let Some(c0) = color_of(tri[0]) {
                    let c1 = color_of(tri[1]).unwrap_or(c0);
                    let c2 = color_of(tri[2]).unwrap_or(c0);
                    mesh.game_attributes.colors.insert(fid, vec![c0, c1, c2]);
                }
            }
        }
    }

    rebuild_edges(&mut mesh)?;
    validate(&mesh)?;
    Ok((mesh, vids))
}

fn patch_tile_pack_mesh_normals(
    pack_mesh: &mut PackMesh,
    grid: &GlobalTerrainGrid,
    tx: u32,
    ty: u32,
    sub: usize,
) {
    let gx0 = tx as usize * sub;
    let gy0 = ty as usize * sub;
    let sub_f = sub as f32;
    for ((&uv, norm_slot), tan_slot) in pack_mesh
        .uvs
        .iter()
        .zip(&mut pack_mesh.normals)
        .zip(&mut pack_mesh.tangents)
    {
        let fx = uv[0] * sub_f;
        let fy = uv[1] * sub_f;
        let lx = fx.round().clamp(0.0, sub_f) as usize;
        let ly = fy.round().clamp(0.0, sub_f) as usize;
        if (fx - lx as f32).abs() <= 1e-3 && (fy - ly as f32).abs() <= 1e-3 {
            let g_idx = (gy0 + ly) * grid.stride + (gx0 + lx);
            let n = grid.normals[g_idx];
            *norm_slot = n;
            // Re-orthogonalize tangent to keep MikkTSpace frame orthonormal.
            let t = *tan_slot;
            let n64 = n.map(f64::from);
            let t64 = [f64::from(t[0]), f64::from(t[1]), f64::from(t[2])];
            let proj = dot(t64, n64);
            let orth = normalize64([
                t64[0] - n64[0] * proj,
                t64[1] - n64[1] * proj,
                t64[2] - n64[2] * proj,
            ]);
            *tan_slot = [orth[0] as f32, orth[1] as f32, orth[2] as f32, t[3]];
        }
    }
}

fn build_tile_convex_collider(tile_mesh: &PolyMesh, sub: usize) -> Result<PolyMesh, ModelError> {
    let (lo, hi) = mesh_bounds(tile_mesh);
    let base_z = lo[2] - 0.15;
    let tile_stride = sub + 1;
    let verts: Vec<[f32; 3]> = tile_mesh.vertices.values().copied().collect();

    // Sample up to 4×4 grid points from top surface plus 4 base corner points (20 points total <= 64).
    let mut pts = Vec::with_capacity(24);
    let sample_steps = sub.min(3);
    for sy in 0..=sample_steps {
        let ly = (sy * sub) / sample_steps.max(1);
        for sx in 0..=sample_steps {
            let lx = (sx * sub) / sample_steps.max(1);
            let idx = ly * tile_stride + lx;
            if let Some(&p) = verts.get(idx) {
                pts.push(p);
            }
        }
    }
    pts.push([lo[0], lo[1], base_z]);
    pts.push([hi[0], lo[1], base_z]);
    pts.push([hi[0], hi[1], base_z]);
    pts.push([lo[0], hi[1], base_z]);

    if let Ok(hull_mesh) = crate::collision::hull(&pts) {
        return Ok(hull_mesh);
    }

    // Fallback to tight axis-aligned box collider.
    let size = [
        (hi[0] - lo[0]).max(0.05),
        (hi[1] - lo[1]).max(0.05),
        (hi[2] - lo[2]).max(0.15),
    ];
    let center = [
        0.5 * (lo[0] + hi[0]),
        0.5 * (lo[1] + hi[1]),
        0.5 * (lo[2] + hi[2]),
    ];
    let mut col = extrude_polygon_2d(
        &[
            [-0.5 * size[0], -0.5 * size[1]],
            [0.5 * size[0], -0.5 * size[1]],
            [0.5 * size[0], 0.5 * size[1]],
            [-0.5 * size[0], 0.5 * size[1]],
        ],
        ExtrudeAxis::Z,
        -0.5 * size[2],
        0.5 * size[2],
    )?;
    for p in col.vertices.values_mut() {
        p[0] += center[0];
        p[1] += center[1];
        p[2] += center[2];
    }
    validate(&col)?;
    Ok(col)
}

fn build_combined_preview_mesh(
    grid: &GlobalTerrainGrid,
    sub: usize,
) -> Result<PolyMesh, ModelError> {
    // Keep preview mesh strictly within GLB 65536-face limit by integer stride if huge.
    let mut step = 1usize;
    while (grid.total_nx / step) * (grid.total_ny / step) * 2 > 65_536 {
        step += 1;
    }
    let nx = grid.total_nx / step;
    let ny = grid.total_ny / step;
    let p_stride = nx + 1;

    let mut mesh = PolyMesh::default();
    let mut vids = Vec::with_capacity(p_stride * (ny + 1));
    let mut g_indices = Vec::with_capacity(p_stride * (ny + 1));

    for py in 0..=ny {
        let gy = (py * step).min(grid.total_ny);
        for px in 0..=nx {
            let gx = (px * step).min(grid.total_nx);
            let g_idx = gy * grid.stride + gx;
            vids.push(add_vertex(&mut mesh, grid.world_positions[g_idx])?);
            g_indices.push(g_idx);
        }
    }

    let inv_sub = 1.0 / (sub as f32);
    for py in 0..ny {
        for px in 0..nx {
            let a = py * p_stride + px;
            let b = a + 1;
            let c = a + p_stride + 1;
            let d = a + p_stride;
            let uv_of = |i: usize| -> [f32; 2] {
                let gi = g_indices[i];
                let gx = gi % grid.stride;
                let gy = gi / grid.stride;
                [gx as f32 * inv_sub, gy as f32 * inv_sub]
            };

            for tri in [[a, b, c], [a, c, d]] {
                let fid = add_face(
                    &mut mesh,
                    tri.map(|i| vids[i]).to_vec(),
                    tri.map(uv_of).to_vec(),
                    0,
                )?;
                if let Some(f) = mesh.faces.get_mut(&fid) {
                    f.shading = FaceShading::Smooth;
                }
                if let Some(cols) = &grid.colors {
                    mesh.game_attributes
                        .colors
                        .insert(fid, tri.map(|i| cols[g_indices[i]]).to_vec());
                }
            }
        }
    }

    rebuild_edges(&mut mesh)?;
    validate(&mesh)?;
    Ok(mesh)
}

fn tile_vertex_color(mesh: &PolyMesh, vid: VertexId) -> Option<[f32; 4]> {
    for (&fid, face) in &mesh.faces {
        if let Some(pos) = face.vertices.iter().position(|&v| v == vid)
            && let Some(cols) = mesh.game_attributes.colors.get(&fid)
        {
            return Some(cols[pos]);
        }
    }
    None
}

/// Build an `N × M` grid of seam-matched streaming terrain tiles with shared continuous noise,
/// shared spline path carving, continuous border normals and `COLOR_0` splat weights, shared PBR
/// textures, optional QEM LODs and convex colliders, and an indexed `MOLDPAK1` streaming container.
pub fn build_tiled_terrain(
    options: &TiledTerrainOptions,
) -> Result<TiledTerrainOutput, ModelError> {
    validate_tiled_terrain_options(options)?;

    let grid = evaluate_global_terrain_grid(options)?;
    let sub = options.subdivisions_per_tile as usize;

    // Synthesize ONE shared tileable PBR 4-PNG material for all N × M terrain chunks.
    let ref_quad = build_reference_uv_quad(options.tile_size)?;
    let synth_maps = synthesize_pbr_material(
        &ref_quad,
        &MaterialSynthOptions {
            preset: options.material_preset,
            resolution: options.texture_resolution,
            scale: 4.0,
            seed: options.seed as u32,
            ao_samples: 8,
            top_coat: options.top_coat,
            ..MaterialSynthOptions::default()
        },
    )?;
    let mut material = Material {
        name: Some(format!("{}_material", options.scene_name)),
        ..Material::default()
    };
    let mut embedded_textures = EmbeddedTextures::new();
    apply_synthesized_maps_to_material(
        &mut material,
        &options.scene_name,
        &synth_maps,
        &mut embedded_textures,
    );
    let mut materials_map = BTreeMap::new();
    materials_map.insert(0u32, material.clone());

    let tile_size_f = f64::from(options.tile_size);
    let min_x = f64::from(options.origin[0]) - 0.5 * f64::from(options.tiles_x) * tile_size_f;
    let min_y = f64::from(options.origin[1]) - 0.5 * f64::from(options.tiles_y) * tile_size_f;

    let tile_count = (options.tiles_x * options.tiles_y) as usize;
    let mut tiles = Vec::with_capacity(tile_count);
    let mut tile_vids = Vec::with_capacity(tile_count);
    let mut pack_assets: Vec<PackAsset> = Vec::with_capacity(tile_count);
    let mut scene_instances = Vec::with_capacity(tile_count);
    let mut total_vertices = 0usize;
    let mut total_triangles = 0usize;

    for ty in 0..options.tiles_y {
        for tx in 0..options.tiles_x {
            let name = format!("tile_{tx}_{ty}");
            let world_origin = [
                (min_x + (f64::from(tx) + 0.5) * tile_size_f) as f32,
                (min_y + (f64::from(ty) + 0.5) * tile_size_f) as f32,
                options.origin[2],
            ];
            let (tile_mesh, vids) = build_tile_mesh(&grid, tx, ty, sub, world_origin)?;
            total_vertices += tile_mesh.vertices.len();
            total_triangles += tile_mesh.faces.len();

            // Optional QEM LODs per tile (boundary edges stay pinned automatically).
            let mut lod_entries = Vec::with_capacity(options.lod_ratios.len());
            if !options.lod_ratios.is_empty()
                && tile_mesh.vertices.len() <= 2048
                && tile_mesh.faces.len() <= 4096
            {
                let base_tris = tile_mesh.faces.len();
                let lod_opts = LodOptions {
                    method: LodMethod::Qem,
                    ..LodOptions::default()
                };
                for (lod_idx, &ratio) in options.lod_ratios.iter().enumerate() {
                    let target = ((base_tris as f32 * ratio).round() as usize)
                        .max(4)
                        .min(base_tris.saturating_sub(1));
                    if target < base_tris
                        && let Ok(qlod) = simplify_with_options(
                            &tile_mesh,
                            target,
                            options.tile_size * 0.25,
                            &lod_opts,
                        )
                    {
                        lod_entries.push((
                            lod_idx + 1,
                            qlod.lod.mesh,
                            qlod.max_cluster_error as f32,
                            0.0_f32,
                        ));
                    }
                }
            }

            // Optional convex hull collider per tile.
            let collider_entries = if options.build_colliders {
                let col_mesh = build_tile_convex_collider(&tile_mesh, sub)?;
                vec![(format!("UCX_{name}"), "convex_hull".to_owned(), col_mesh)]
            } else {
                Vec::new()
            };

            let mut asset = pack_asset_from_mesh(
                &name,
                &tile_mesh,
                &lod_entries,
                &collider_entries,
                &materials_map,
                &embedded_textures,
                None,
            )?;

            // Override GPU buffer normals with exact global continuous seam-matched normals.
            for pack_lod in &mut asset.lods {
                patch_tile_pack_mesh_normals(pack_lod, &grid, tx, ty, sub);
            }

            let (rotation_quat, matrix) = trs_yaw_matrix(world_origin, 0.0, [1.0, 1.0, 1.0]);
            scene_instances.push(PackSceneInstance {
                name: name.clone(),
                prototype: name.clone(),
                layer: "terrain".to_owned(),
                translation: world_origin,
                rotation_quat,
                scale: [1.0, 1.0, 1.0],
                matrix,
            });

            pack_assets.push(asset);
            tile_vids.push(vids);
            tiles.push(TerrainTile {
                name,
                tx,
                ty,
                world_origin,
                mesh: tile_mesh,
                border_normals_matched: true,
            });
        }
    }

    // Measure exact seam position and COLOR_0 discrepancies across all internal tile borders.
    let tile_stride = sub + 1;
    let tx_count = options.tiles_x as usize;
    let ty_count = options.tiles_y as usize;
    let mut max_seam_pos_error = 0.0_f32;
    let mut max_seam_color_error = 0.0_f32;

    let compare_border_pair = |idx_a: usize,
                               v_local_a: usize,
                               idx_b: usize,
                               v_local_b: usize,
                               max_pos: &mut f32,
                               max_col: &mut f32| {
        let ta = &tiles[idx_a];
        let tb = &tiles[idx_b];
        let va = tile_vids[idx_a][v_local_a];
        let vb = tile_vids[idx_b][v_local_b];
        let pa = ta.mesh.vertices[&va];
        let pb = tb.mesh.vertices[&vb];
        let wa = [
            ta.world_origin[0] + pa[0],
            ta.world_origin[1] + pa[1],
            ta.world_origin[2] + pa[2],
        ];
        let wb = [
            tb.world_origin[0] + pb[0],
            tb.world_origin[1] + pb[1],
            tb.world_origin[2] + pb[2],
        ];
        let dx = wa[0] - wb[0];
        let dy = wa[1] - wb[1];
        let dz = wa[2] - wb[2];
        let dist = (dx * dx + dy * dy + dz * dz).sqrt();
        if dist > *max_pos {
            *max_pos = dist;
        }
        if let (Some(ca), Some(cb)) = (
            tile_vertex_color(&ta.mesh, va),
            tile_vertex_color(&tb.mesh, vb),
        ) {
            for (a, b) in ca.iter().zip(cb.iter()) {
                let diff = (a - b).abs();
                if diff > *max_col {
                    *max_col = diff;
                }
            }
        }
    };

    // East-West internal borders.
    for ty in 0..ty_count {
        for tx in 0..tx_count.saturating_sub(1) {
            let idx_a = ty * tx_count + tx;
            let idx_b = ty * tx_count + tx + 1;
            for ly in 0..=sub {
                compare_border_pair(
                    idx_a,
                    ly * tile_stride + sub,
                    idx_b,
                    ly * tile_stride,
                    &mut max_seam_pos_error,
                    &mut max_seam_color_error,
                );
            }
        }
    }
    // North-South internal borders.
    for ty in 0..ty_count.saturating_sub(1) {
        for tx in 0..tx_count {
            let idx_a = ty * tx_count + tx;
            let idx_b = (ty + 1) * tx_count + tx;
            for lx in 0..=sub {
                compare_border_pair(
                    idx_a,
                    sub * tile_stride + lx,
                    idx_b,
                    lx,
                    &mut max_seam_pos_error,
                    &mut max_seam_color_error,
                );
            }
        }
    }

    let combined_preview_mesh = build_combined_preview_mesh(&grid, sub)?;
    let scene_bounds = mesh_bounds(&combined_preview_mesh);
    let pack = MoldPack {
        assets: pack_assets,
        scenes: vec![PackScene {
            name: options.scene_name.clone(),
            bounds: scene_bounds,
            instances: scene_instances,
        }],
    };

    Ok(TiledTerrainOutput {
        tiles,
        material,
        embedded_textures,
        pack,
        combined_preview_mesh,
        total_vertices,
        total_triangles,
        max_seam_pos_error,
        max_seam_color_error,
    })
}

// ---------------------------------------------------------------------------
// 2. Modular 1-Draw-Call Level Kit Implementation
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
enum ExtrudeAxis {
    X,
    Y,
    Z,
}

/// Extrude a simple CCW 2D polygon along `axis` from `start` to `end` into a watertight solid.
fn extrude_polygon_2d(
    profile: &[[f32; 2]],
    axis: ExtrudeAxis,
    start: f32,
    end: f32,
) -> Result<PolyMesh, ModelError> {
    let n = profile.len();
    if !(3..=64).contains(&n) || !start.is_finite() || !end.is_finite() || end <= start {
        return Err(invalid(
            "extrude_polygon_2d requires 3..=64 points and finite end > start",
        ));
    }

    let map_pt = |uv: [f32; 2], w: f32| -> [f32; 3] {
        match axis {
            ExtrudeAxis::X => [w, uv[0], uv[1]],
            ExtrudeAxis::Y => [uv[0], w, uv[1]],
            ExtrudeAxis::Z => [uv[0], uv[1], w],
        }
    };

    let mut mesh = PolyMesh::default();
    let mut start_ids = Vec::with_capacity(n);
    let mut end_ids = Vec::with_capacity(n);
    for &p in profile {
        start_ids.push(add_vertex(&mut mesh, map_pt(p, start))?);
    }
    for &p in profile {
        end_ids.push(add_vertex(&mut mesh, map_pt(p, end))?);
    }

    // Normalize 2D profile bounds into [0, 1]^2 for initial cap UVs before smart unwrap.
    let mut u_lo = f32::INFINITY;
    let mut u_hi = f32::NEG_INFINITY;
    let mut v_lo = f32::INFINITY;
    let mut v_hi = f32::NEG_INFINITY;
    for &p in profile {
        u_lo = u_lo.min(p[0]);
        u_hi = u_hi.max(p[0]);
        v_lo = v_lo.min(p[1]);
        v_hi = v_hi.max(p[1]);
    }
    let du = (u_hi - u_lo).max(1e-4);
    let dv = (v_hi - v_lo).max(1e-4);
    let cap_uvs: Vec<[f32; 2]> = profile
        .iter()
        .map(|p| [(p[0] - u_lo) / du, (p[1] - v_lo) / dv])
        .collect();

    // Right-handed outward cap orientation depends on whether (u_axis × v_axis) aligns with +w or -w.
    match axis {
        ExtrudeAxis::X | ExtrudeAxis::Z => {
            let mut bot_v = start_ids.clone();
            bot_v.reverse();
            let mut bot_uv = cap_uvs.clone();
            bot_uv.reverse();
            add_face(&mut mesh, bot_v, bot_uv, 0)?;
            add_face(&mut mesh, end_ids.clone(), cap_uvs, 0)?;
            for i in 0..n {
                let j = (i + 1) % n;
                add_face(
                    &mut mesh,
                    vec![start_ids[i], start_ids[j], end_ids[j], end_ids[i]],
                    vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
                    0,
                )?;
            }
        }
        ExtrudeAxis::Y => {
            // In 3D [u, w, v], (+x) × (+z) = -y, so start (-Y) keeps CCW and end (+Y) reverses.
            add_face(&mut mesh, start_ids.clone(), cap_uvs.clone(), 0)?;
            let mut back_v = end_ids.clone();
            back_v.reverse();
            let mut back_uv = cap_uvs;
            back_uv.reverse();
            add_face(&mut mesh, back_v, back_uv, 0)?;
            for i in 0..n {
                let j = (i + 1) % n;
                add_face(
                    &mut mesh,
                    vec![start_ids[j], start_ids[i], end_ids[i], end_ids[j]],
                    vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
                    0,
                )?;
            }
        }
    }

    rebuild_edges(&mut mesh)?;
    validate(&mesh)?;
    Ok(mesh)
}

/// Loft strictly ascending CCW horizontal rings with identical vertex count into a watertight solid.
fn loft_closed_rings(rings: &[Vec<[f32; 3]>]) -> Result<PolyMesh, ModelError> {
    if rings.len() < 2 {
        return Err(invalid("loft_closed_rings requires at least 2 rings"));
    }
    let sides = rings[0].len();
    if !(3..=64).contains(&sides) || rings.iter().any(|r| r.len() != sides) {
        return Err(invalid(
            "loft_closed_rings requires uniform 3..=64 vertex rings",
        ));
    }

    let mut mesh = PolyMesh::default();
    let mut ring_ids: Vec<Vec<VertexId>> = Vec::with_capacity(rings.len());
    for ring in rings {
        let mut ids = Vec::with_capacity(sides);
        for &p in ring {
            ids.push(add_vertex(&mut mesh, p)?);
        }
        ring_ids.push(ids);
    }

    let cap_uv = |ring: &[[f32; 3]]| -> Vec<[f32; 2]> {
        let mut lo = [f32::INFINITY; 2];
        let mut hi = [f32::NEG_INFINITY; 2];
        for p in ring {
            lo[0] = lo[0].min(p[0]);
            hi[0] = hi[0].max(p[0]);
            lo[1] = lo[1].min(p[1]);
            hi[1] = hi[1].max(p[1]);
        }
        let dx = (hi[0] - lo[0]).max(1e-4);
        let dy = (hi[1] - lo[1]).max(1e-4);
        ring.iter()
            .map(|p| [(p[0] - lo[0]) / dx, (p[1] - lo[1]) / dy])
            .collect()
    };

    // Bottom cap (reversed for -Z outward normal).
    let mut bot_v = ring_ids[0].clone();
    bot_v.reverse();
    let mut bot_uv = cap_uv(&rings[0]);
    bot_uv.reverse();
    add_face(&mut mesh, bot_v, bot_uv, 0)?;

    // Side bands emitted as guaranteed-planar triangles.
    let bands = rings.len() - 1;
    for r in 0..bands {
        let v0 = r as f32 / bands as f32;
        let v1 = (r + 1) as f32 / bands as f32;
        for i in 0..sides {
            let j = (i + 1) % sides;
            let u0 = i as f32 / sides as f32;
            let u1 = (i + 1) as f32 / sides as f32;
            let a = ring_ids[r][i];
            let b = ring_ids[r][j];
            let c = ring_ids[r + 1][j];
            let d = ring_ids[r + 1][i];
            add_face(
                &mut mesh,
                vec![a, b, c],
                vec![[u0, v0], [u1, v0], [u1, v1]],
                0,
            )?;
            add_face(
                &mut mesh,
                vec![a, c, d],
                vec![[u0, v0], [u1, v1], [u0, v1]],
                0,
            )?;
        }
    }

    // Top cap (CCW for +Z outward normal).
    let last = rings.len() - 1;
    add_face(&mut mesh, ring_ids[last].clone(), cap_uv(&rings[last]), 0)?;

    rebuild_edges(&mut mesh)?;
    validate(&mesh)?;
    Ok(mesh)
}

fn validate_modular_kit_options(options: &ModularKitOptions) -> Result<(), ModelError> {
    if !options.grid_size.is_finite() || !(0.5..=16.0).contains(&options.grid_size) {
        return Err(invalid("grid_size must be finite and in 0.5..=16.0"));
    }
    if !options.wall_height.is_finite() || !(1.0..=16.0).contains(&options.wall_height) {
        return Err(invalid("wall_height must be finite and in 1.0..=16.0"));
    }
    if !options.wall_thickness.is_finite()
        || !(0.05..=2.0).contains(&options.wall_thickness)
        || options.wall_thickness >= options.grid_size * 0.45
    {
        return Err(invalid(
            "wall_thickness must be finite, in 0.05..=2.0, and < grid_size * 0.45",
        ));
    }
    if options.pieces.is_empty() {
        return Err(invalid("pieces must contain at least one ModularPieceKind"));
    }
    if !options.top_coat_amount.is_finite() || !(0.0..=1.0).contains(&options.top_coat_amount) {
        return Err(invalid("top_coat_amount must be finite and in 0.0..=1.0"));
    }
    if !(64..=1024).contains(&options.texture_resolution) {
        return Err(invalid("texture_resolution must be in 64..=1024"));
    }
    validate_label(&options.material_name, "material_name")?;
    validate_label(&options.scene_name, "scene_name")?;
    Ok(())
}

fn build_modular_piece_mesh(
    kind: ModularPieceKind,
    options: &ModularKitOptions,
) -> Result<PolyMesh, ModelError> {
    let g = options.grid_size;
    let h = options.wall_height;
    let t = options.wall_thickness;
    let half_g = 0.5 * g;
    let half_t = 0.5 * t;

    let mut mesh = match kind {
        ModularPieceKind::FloorTile => {
            let slab_h = (t * 0.5).max(0.05);
            let chamfer = (slab_h * 0.18).min(g * 0.04);
            let top_half = (half_g - chamfer).max(half_g * 0.5);
            let square = |r: f32, z: f32| -> Vec<[f32; 3]> {
                vec![[-r, -r, z], [r, -r, z], [r, r, z], [-r, r, z]]
            };
            loft_closed_rings(&[
                square(half_g, 0.0),
                square(half_g, slab_h * 0.8),
                square(top_half, slab_h),
            ])?
        }
        ModularPieceKind::Wall => {
            let plinth_h = (h * 0.10).clamp(0.08, 0.35).min(h * 0.25);
            let cornice_h = (h * 0.08).clamp(0.06, 0.28).min(h * 0.25);
            let chamfer_z = (plinth_h * 0.25).min(cornice_h * 0.25).min(0.05);
            let body_y = (half_t * 0.86).max(0.01);
            let profile = [
                [-half_t, 0.0],
                [half_t, 0.0],
                [half_t, plinth_h - chamfer_z],
                [body_y, plinth_h],
                [body_y, h - cornice_h],
                [half_t, h - cornice_h + chamfer_z],
                [half_t, h],
                [-half_t, h],
                [-half_t, h - cornice_h + chamfer_z],
                [-body_y, h - cornice_h],
                [-body_y, plinth_h],
                [-half_t, plinth_h - chamfer_z],
            ];
            extrude_polygon_2d(&profile, ExtrudeAxis::X, -half_g, half_g)?
        }
        ModularPieceKind::Doorway => {
            let door_half_w = (g * 0.26).clamp(0.12, half_g * 0.65);
            let door_h = (h * 0.72).clamp(0.4, h - 0.15);
            let profile = [
                [-half_g, 0.0],
                [-door_half_w, 0.0],
                [-door_half_w, door_h],
                [door_half_w, door_h],
                [door_half_w, 0.0],
                [half_g, 0.0],
                [half_g, h],
                [-half_g, h],
            ];
            extrude_polygon_2d(&profile, ExtrudeAxis::Y, -half_t, half_t)?
        }
        ModularPieceKind::Archway => {
            let mut arch_r = (g * 0.30).clamp(0.12, half_g * 0.70);
            let crown_margin = (h * 0.12).max(0.10);
            let spring_z = (h - crown_margin - arch_r).max(h * 0.35);
            if spring_z + arch_r > h - 0.08 {
                arch_r = (h - 0.08 - spring_z).max(0.08);
            }
            const ARCH_SEGS: usize = 5;
            let mut profile = Vec::with_capacity(7 + ARCH_SEGS);
            profile.push([-half_g, 0.0]);
            profile.push([-arch_r, 0.0]);
            for k in 0..=ARCH_SEGS {
                let angle = PI * (1.0 - k as f64 / ARCH_SEGS as f64);
                let ax = (f64::from(arch_r) * angle.cos()) as f32;
                let az = (f64::from(spring_z) + f64::from(arch_r) * angle.sin()) as f32;
                profile.push([ax, az]);
            }
            profile.push([arch_r, 0.0]);
            profile.push([half_g, 0.0]);
            profile.push([half_g, h]);
            profile.push([-half_g, h]);
            extrude_polygon_2d(&profile, ExtrudeAxis::Y, -half_t, half_t)?
        }
        ModularPieceKind::Corner => {
            let profile = [
                [-half_t, -half_t],
                [half_g, -half_t],
                [half_g, half_t],
                [half_t, half_t],
                [half_t, half_g],
                [-half_t, half_g],
            ];
            extrude_polygon_2d(&profile, ExtrudeAxis::Z, 0.0, h)?
        }
        ModularPieceKind::Pillar => {
            let plinth_r = (half_t * 1.15).min(half_g * 0.45);
            let shaft_bot_r = plinth_r * 0.72;
            let shaft_top_r = plinth_r * 0.60;
            let plinth_h = (h * 0.12).clamp(0.10, 0.40).min(h * 0.25);
            let cap_h = (h * 0.12).clamp(0.10, 0.40).min(h * 0.25);
            let oct = |apothem: f32, z: f32| -> Vec<[f32; 3]> {
                let r = f64::from(apothem) / (PI / 8.0).cos();
                (0..8)
                    .map(|k| {
                        let a = (k as f64 + 0.5) * TAU / 8.0;
                        [(r * a.cos()) as f32, (r * a.sin()) as f32, z]
                    })
                    .collect()
            };
            loft_closed_rings(&[
                oct(plinth_r, 0.0),
                oct(plinth_r, plinth_h * 0.72),
                oct(shaft_bot_r, plinth_h),
                oct(shaft_top_r, h - cap_h),
                oct(plinth_r, h - cap_h * 0.72),
                oct(plinth_r, h),
            ])?
        }
        ModularPieceKind::Stairs => {
            const STEPS: usize = 6;
            let stair_h = h * 0.5;
            let mut profile = Vec::with_capacity(3 + STEPS * 2);
            profile.push([-half_g, 0.0]);
            profile.push([half_g, 0.0]);
            profile.push([half_g, stair_h]);
            for s in (0..STEPS).rev() {
                let y_front = -half_g + (s as f32) * (g / STEPS as f32);
                let z_top = ((s + 1) as f32) * (stair_h / STEPS as f32);
                let z_bot = (s as f32) * (stair_h / STEPS as f32);
                profile.push([y_front, z_top]);
                if s > 0 {
                    profile.push([y_front, z_bot]);
                }
            }
            extrude_polygon_2d(&profile, ExtrudeAxis::X, -half_g, half_g)?
        }
    };

    // Unwrap cleanly into [0, 1]^2 for the shared trim-sheet PBR material slot 0.
    let face_ids: Vec<FaceId> = mesh.faces.keys().copied().collect();
    smart_unwrap_and_pack(
        &mut mesh,
        &face_ids,
        &SmartUvOptions {
            angle_limit_deg: 45.0,
            margin: 0.02,
            texel_density: None,
            texture_size: options.texture_resolution,
        },
    )?;
    validate(&mesh)?;
    Ok(mesh)
}

fn append_translated_mesh(
    dst: &mut PolyMesh,
    src: &PolyMesh,
    offset: [f32; 3],
) -> Result<(), ModelError> {
    let mut v_map = BTreeMap::new();
    for (&old_v, &p) in &src.vertices {
        let new_v = add_vertex(dst, [p[0] + offset[0], p[1] + offset[1], p[2] + offset[2]])?;
        v_map.insert(old_v, new_v);
    }
    for (&old_f, face) in &src.faces {
        let verts: Vec<VertexId> = face.vertices.iter().map(|v| v_map[v]).collect();
        let new_f = add_face(dst, verts, face.corner_uvs.clone(), face.material)?;
        if let Some(f) = dst.faces.get_mut(&new_f) {
            f.shading = face.shading;
            f.quad_diagonal = face.quad_diagonal;
        }
        if let Some(cols) = src.game_attributes.colors.get(&old_f) {
            dst.game_attributes.colors.insert(new_f, cols.clone());
        }
        if let Some(uv1) = src.game_attributes.uv1.get(&old_f) {
            dst.game_attributes.uv1.insert(new_f, uv1.clone());
        }
    }
    Ok(())
}

fn build_modular_courtyard_scene(
    pieces: &[ModularPiece],
    options: &ModularKitOptions,
) -> PackScene {
    let g = options.grid_size;
    let present: BTreeMap<ModularPieceKind, &ModularPiece> =
        pieces.iter().map(|p| (p.kind, p)).collect();
    let mut instances = Vec::new();
    let mut scene_lo = [f32::INFINITY; 3];
    let mut scene_hi = [f32::NEG_INFINITY; 3];

    let mut push_inst = |inst_name: String, piece: &ModularPiece, pos: [f32; 3], yaw_deg: f32| {
        let yaw_rad = yaw_deg.to_radians();
        let (rotation_quat, matrix) = trs_yaw_matrix(pos, yaw_rad, [1.0, 1.0, 1.0]);
        // Expand conservative rotated AABB bounds around pos.
        let r = piece.bounds_min[..2]
            .iter()
            .chain(&piece.bounds_max[..2])
            .map(|v| v.abs())
            .fold(0.0_f32, f32::max)
            .max(g * 0.5);
        scene_lo[0] = scene_lo[0].min(pos[0] - r);
        scene_lo[1] = scene_lo[1].min(pos[1] - r);
        scene_lo[2] = scene_lo[2].min(pos[2] + piece.bounds_min[2]);
        scene_hi[0] = scene_hi[0].max(pos[0] + r);
        scene_hi[1] = scene_hi[1].max(pos[1] + r);
        scene_hi[2] = scene_hi[2].max(pos[2] + piece.bounds_max[2]);

        instances.push(PackSceneInstance {
            name: inst_name,
            prototype: piece.name.clone(),
            layer: "modular_kit".to_owned(),
            translation: pos,
            rotation_quat,
            scale: [1.0, 1.0, 1.0],
            matrix,
        });
    };

    if present.len() == ModularPieceKind::all().len() {
        // Full 7-piece courtyard / corridor snapped cleanly to multiples of `grid_size`.
        let floor = present[&ModularPieceKind::FloorTile];
        for iy in 0..2 {
            for ix in 0..2 {
                push_inst(
                    format!("floor_{ix}_{iy}"),
                    floor,
                    [ix as f32 * g, iy as f32 * g, 0.0],
                    0.0,
                );
            }
        }
        push_inst(
            "south_wall".into(),
            present[&ModularPieceKind::Wall],
            [0.0, -g, 0.0],
            0.0,
        );
        push_inst(
            "south_doorway".into(),
            present[&ModularPieceKind::Doorway],
            [g, -g, 0.0],
            0.0,
        );
        push_inst(
            "north_archway".into(),
            present[&ModularPieceKind::Archway],
            [0.0, 2.0 * g, 0.0],
            0.0,
        );
        push_inst(
            "north_wall".into(),
            present[&ModularPieceKind::Wall],
            [g, 2.0 * g, 0.0],
            0.0,
        );
        push_inst(
            "sw_corner".into(),
            present[&ModularPieceKind::Corner],
            [-g, -g, 0.0],
            0.0,
        );
        push_inst(
            "center_pillar".into(),
            present[&ModularPieceKind::Pillar],
            [0.0, g, 0.0],
            0.0,
        );
        push_inst(
            "east_stairs".into(),
            present[&ModularPieceKind::Stairs],
            [2.0 * g, 0.0, 0.0],
            0.0,
        );
    } else {
        for (idx, piece) in pieces.iter().enumerate() {
            push_inst(
                format!("{}_{idx}", piece.name),
                piece,
                [idx as f32 * g, 0.0, 0.0],
                0.0,
            );
        }
    }

    if !scene_lo[0].is_finite() {
        scene_lo = [0.0; 3];
        scene_hi = [0.0; 3];
    }

    PackScene {
        name: options.scene_name.clone(),
        bounds: (scene_lo, scene_hi),
        instances,
    }
}

/// Build a grid-snapping 1-draw-call modular level kit sharing a single synthesized PBR trim-sheet
/// material (`slot 0`), packed into both an indexed `MoldPack` and a 1-primitive bundled `.glb`.
pub fn build_modular_kit(options: &ModularKitOptions) -> Result<ModularKitOutput, ModelError> {
    validate_modular_kit_options(options)?;

    // Deduplicate requested piece kinds while preserving caller order.
    let mut seen = BTreeSet::new();
    let mut ordered_kinds = Vec::with_capacity(options.pieces.len());
    for &kind in &options.pieces {
        if seen.insert(kind) {
            ordered_kinds.push(kind);
        }
    }

    // Synthesize ONE shared PBR trim-sheet texture set (4 PNGs) on material slot 0.
    let trim_ref = build_reference_uv_quad(options.grid_size)?;
    let synth_maps = synthesize_pbr_material(
        &trim_ref,
        &MaterialSynthOptions {
            preset: options.material_preset,
            resolution: options.texture_resolution,
            scale: 4.0,
            seed: 42,
            ao_samples: 8,
            top_coat: options.top_coat,
            top_coat_amount: options.top_coat_amount,
            ..MaterialSynthOptions::default()
        },
    )?;
    let mut material = Material {
        name: Some(options.material_name.clone()),
        ..Material::default()
    };
    let mut embedded_textures = EmbeddedTextures::new();
    apply_synthesized_maps_to_material(
        &mut material,
        &options.material_name,
        &synth_maps,
        &mut embedded_textures,
    );
    let mut materials_map = BTreeMap::new();
    materials_map.insert(0u32, material.clone());

    let mut pieces = Vec::with_capacity(ordered_kinds.len());
    let mut pack_assets = Vec::with_capacity(ordered_kinds.len());
    let mut showcase_mesh = PolyMesh::default();
    let showcase_spacing = options.grid_size * 1.25;

    for (idx, kind) in ordered_kinds.into_iter().enumerate() {
        let name = format!("kit_{}", kind.as_str());
        let mesh = build_modular_piece_mesh(kind, options)?;
        let (bounds_min, bounds_max) = mesh_bounds(&mesh);

        let asset = pack_asset_from_mesh(
            &name,
            &mesh,
            &[],
            &[],
            &materials_map,
            &embedded_textures,
            None,
        )?;
        pack_assets.push(asset);

        // Place side-by-side with explicit gap so `validate(&showcase_mesh)` has zero contacts.
        append_translated_mesh(
            &mut showcase_mesh,
            &mesh,
            [idx as f32 * showcase_spacing, 0.0, 0.0],
        )?;

        pieces.push(ModularPiece {
            kind,
            name,
            mesh,
            bounds_min,
            bounds_max,
        });
    }

    rebuild_edges(&mut showcase_mesh)?;
    validate(&showcase_mesh)?;

    let mut export_opts = export::Options::default();
    export_opts.materials.insert(0, material.clone());
    let single_draw_call_glb = export::glb_with_textures_named(
        &showcase_mesh,
        &export_opts,
        &embedded_textures,
        &options.scene_name,
    )?;

    let scene = build_modular_courtyard_scene(&pieces, options);
    let pack = MoldPack {
        assets: pack_assets,
        scenes: vec![scene],
    };

    Ok(ModularKitOutput {
        pieces,
        material,
        embedded_textures,
        pack,
        showcase_mesh,
        single_draw_call_glb,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::export_checks::check_glb_bytes;
    use crate::game::counts;
    use serde_json::{Value, json};

    fn glb_json_chunk(glb: &[u8]) -> Value {
        assert!(glb.len() >= 20, "GLB too short");
        assert_eq!(&glb[0..4], b"glTF");
        let json_len = u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize;
        assert_eq!(&glb[16..20], b"JSON");
        serde_json::from_slice(&glb[20..20 + json_len]).unwrap()
    }

    fn boundary_edge_count(mesh: &PolyMesh) -> usize {
        counts(mesh)
            .expect("edge incidence")
            .values()
            .filter(|&&c| c == 1)
            .count()
    }

    #[test]
    fn tiled_terrain_2x2_river_has_zero_seam_cracks_matched_normals_and_streaming_moldpack() {
        let opts = TiledTerrainOptions {
            tiles_x: 2,
            tiles_y: 2,
            tile_size: 8.0,
            subdivisions_per_tile: 8,
            height_scale: 1.6,
            seed: 42,
            origin: [0.0, 0.0, 0.0],
            carve_kind: Some(CarveKind::River),
            path_points: vec![[-7.5, -3.0], [0.0, 0.5], [7.5, 3.0]],
            path_width: 2.0,
            path_depth: 0.9,
            path_bank_slope: 0.75,
            vertex_color_mode: Some(VertexColorMode::TerrainSplat),
            material_preset: MaterialPreset::WeatheredStone,
            top_coat: Some(TopCoatKind::Moss),
            texture_resolution: 64,
            lod_ratios: vec![0.5],
            build_colliders: true,
            scene_name: "river_valley".to_owned(),
        };

        let out = build_tiled_terrain(&opts).expect("2x2 river terrain builds");
        assert_eq!(out.tiles.len(), 4);
        assert!(
            out.max_seam_pos_error < 1e-5,
            "expected zero seam position cracks, got {}",
            out.max_seam_pos_error
        );
        assert!(
            out.max_seam_color_error < 1e-5,
            "expected zero seam color discontinuity, got {}",
            out.max_seam_color_error
        );
        assert_eq!(out.embedded_textures.len(), 4);
        validate(&out.combined_preview_mesh).expect("combined preview mesh validates");
        for tile in &out.tiles {
            assert!(tile.border_normals_matched);
            validate(&tile.mesh).expect("tile mesh validates");
            assert_eq!(
                tile.mesh.game_attributes.colors.len(),
                tile.mesh.faces.len()
            );
        }

        // Verify exact bit-matched border normals in PackMesh::normals across tile_0_0 <-> tile_1_0.
        let bytes = out.pack.to_bytes().expect("MOLDPAK1 encodes");
        let index = MoldPack::inspect_index(&bytes).expect("MOLDPAK1 index parses");
        assert_eq!(index.assets.len(), 4);
        assert_eq!(index.scenes.len(), 1);

        let t00 = MoldPack::load_asset_by_name(&bytes, "tile_0_0").expect("stream tile_0_0");
        let t10 = MoldPack::load_asset_by_name(&bytes, "tile_1_0").expect("stream tile_1_0");
        let t11 = MoldPack::load_asset_by_name(&bytes, "tile_1_1").expect("stream tile_1_1");
        assert_eq!(t11.name, "tile_1_1");
        assert_eq!(t11.textures.len(), 4);
        assert!(!t11.colliders.is_empty());
        assert!(t11.lods.len() >= 2, "expected LOD0 + LOD1 on tile_1_1");
        assert_eq!(t11.lods[0].colors.len(), t11.lods[0].positions.len());

        let m00 = &t00.lods[0];
        let m10 = &t10.lods[0];
        let mut matched_border_verts = 0usize;
        for (i, &uv0) in m00.uvs.iter().enumerate() {
            if (uv0[0] - 1.0).abs() < 1e-4 {
                let mut found_partner = false;
                for (j, &uv1) in m10.uvs.iter().enumerate() {
                    if uv1[0].abs() < 1e-4 && (uv1[1] - uv0[1]).abs() < 1e-4 {
                        assert_eq!(
                            m00.normals[i], m10.normals[j],
                            "shared border normal must match bit-for-bit across tile_0_0 and tile_1_0"
                        );
                        found_partner = true;
                    }
                }
                assert!(
                    found_partner,
                    "matching west border vertex on tile_1_0 for uv {uv0:?}"
                );
                matched_border_verts += 1;
            }
        }
        assert!(matched_border_verts >= 9);
    }

    #[test]
    fn modular_kit_all_7_pieces_are_watertight_grid_snapped_and_single_material() {
        let opts = ModularKitOptions {
            grid_size: 2.0,
            wall_height: 3.0,
            wall_thickness: 0.35,
            pieces: ModularPieceKind::all(),
            material_preset: MaterialPreset::WeatheredStone,
            top_coat: Some(TopCoatKind::Moss),
            top_coat_amount: 0.35,
            texture_resolution: 64,
            material_name: "dungeon_stone_trim".to_owned(),
            scene_name: "dungeon_courtyard".to_owned(),
        };

        let out = build_modular_kit(&opts).expect("modular kit builds");
        assert_eq!(out.pieces.len(), 7);
        assert_eq!(out.embedded_textures.len(), 4);
        validate(&out.showcase_mesh).expect("showcase mesh validates with zero contacts");

        let half_g = 0.5 * opts.grid_size;
        for piece in &out.pieces {
            validate(&piece.mesh)
                .unwrap_or_else(|e| panic!("piece {} failed validate: {e}", piece.name));
            assert_eq!(
                boundary_edge_count(&piece.mesh),
                0,
                "piece {} must be watertight (0 boundary edges)",
                piece.name
            );
            assert!(
                piece.bounds_min[2].abs() < 1e-5,
                "piece {} must rest on z == 0.0, got {}",
                piece.name,
                piece.bounds_min[2]
            );
            assert!(
                piece.bounds_min[0] >= -half_g - 1e-5 && piece.bounds_max[0] <= half_g + 1e-5,
                "piece {} X bounds {:?}..{:?} must snap within grid_size",
                piece.name,
                piece.bounds_min[0],
                piece.bounds_max[0]
            );
            assert!(
                piece.bounds_min[1] >= -half_g - 1e-5 && piece.bounds_max[1] <= half_g + 1e-5,
                "piece {} Y bounds {:?}..{:?} must snap within grid_size",
                piece.name,
                piece.bounds_min[1],
                piece.bounds_max[1]
            );
            assert!(
                piece.mesh.faces.values().all(|f| f.material == 0),
                "piece {} must use single shared material slot 0",
                piece.name
            );
        }

        // Verify 1-draw-call GLB: 1 mesh, 1 primitive, 1 material, 4 embedded PNG images.
        let check = check_glb_bytes(&out.single_draw_call_glb).expect("GLB check runs");
        assert_eq!(check["ok"], json!(true), "{check}");
        let doc = glb_json_chunk(&out.single_draw_call_glb);
        assert_eq!(doc["meshes"].as_array().unwrap().len(), 1);
        assert_eq!(doc["meshes"][0]["primitives"].as_array().unwrap().len(), 1);
        assert_eq!(doc["materials"].as_array().unwrap().len(), 1);
        assert_eq!(doc["images"].as_array().unwrap().len(), 4);

        // Verify indexed MOLDPAK1 lazy streaming by name.
        let bytes = out.pack.to_bytes().expect("MOLDPAK1 encodes");
        let index = MoldPack::inspect_index(&bytes).expect("MOLDPAK1 index parses");
        assert_eq!(index.assets.len(), 7);
        assert_eq!(index.scenes.len(), 1);
        let archway =
            MoldPack::load_asset_by_name(&bytes, "kit_archway").expect("stream kit_archway");
        assert_eq!(archway.name, "kit_archway");
        assert_eq!(archway.materials.len(), 1);
        assert_eq!(archway.textures.len(), 4);
    }
}
