//! Perceptual gameplay-camera readability audit and deterministic visual diffing.
//!
//! Renders a mesh from gameplay camera distances/FOVs (e.g., third-person 12m or isometric 16m),
//! computes silhouette coverage, aspect ratio, isoperimetric distinctiveness, negative-space
//! pockets, focal-vs-body role luminance contrast, and interior Sobel shading gradient energy,
//! and provides deterministic PNG visual diffing (PSNR, windowed SSIM, changed-pixel fraction,
//! and per-pixel delta heatmap PNG).

use crate::{
    CameraOverride, CameraView, OverlayFlags, RenderOptions, RenderOverlayData, Result,
    ShadingMode, mesh_bounds, render_materials_from_pbr, render_png,
};
use mesh_model::{FaceId, PolyMesh, face_triangles, game::export::Material};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::io::Cursor;

const RASTERIZER_FOV_Y_DEG: f32 = 35.0;
const MIN_AUDIT_SIZE: u32 = 64;
const MAX_AUDIT_SIZE: u32 = 512;
const DEFAULT_AUDIT_SIZE: u32 = 192;

/// Named camera viewpoint evaluated during a gameplay readability audit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GameplayAuditAngle {
    Front,
    ThreeQuarter,
    Side,
    Back,
}

impl GameplayAuditAngle {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Front => "front",
            Self::ThreeQuarter => "three_quarter",
            Self::Side => "side",
            Self::Back => "back",
        }
    }

    /// Horizontal azimuth in degrees in the XY plane around `+Z` (`0°` = looking from `-Y` toward `+Y`).
    fn azimuth_deg(self) -> f32 {
        match self {
            Self::Front => 0.0,
            Self::ThreeQuarter => 38.0,
            Self::Side => 90.0,
            Self::Back => 180.0,
        }
    }
}

/// Configuration for [`audit_gameplay_readability`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GameplayAuditOptions {
    /// Camera distance from asset center in model units / meters (e.g., `12.0` third-person, `16.0` isometric).
    pub camera_distance: f32,
    /// Vertical field of view in degrees (default `45.0`).
    pub fov_deg: f32,
    /// Camera elevation above the horizontal plane in degrees (default `18.0`, isometric ~`35.0`).
    pub elevation_deg: f32,
    /// Square render resolution in pixels (`64..=512`, default `192`).
    pub size: u32,
    /// Angles to evaluate (default `[Front, ThreeQuarter, Side]`).
    pub angles: Vec<GameplayAuditAngle>,
    /// Optional shading mode override; defaults to `Material` when materials/textures are present, else `Clay`.
    pub shading: Option<ShadingMode>,
    /// Semantic focal role names (without leading `$`) compared against `body_roles` for value contrast.
    pub focal_roles: Vec<String>,
    /// Semantic secondary/body role names (without leading `$`) compared against `focal_roles`.
    pub body_roles: Vec<String>,
    /// Minimum acceptable mean silhouette coverage fraction in `(0, 1]`.
    pub min_silhouette_coverage: f32,
    /// Minimum acceptable mean distinctiveness score (`isoperimetric + negative_space_bonus`).
    pub min_distinctiveness: f32,
    /// Minimum acceptable luminance delta (`0..=1`) between focal and body roles (or top vs base bands).
    pub min_role_value_contrast: f32,
    /// Minimum acceptable mean interior Sobel gradient magnitude (`0..=1`) for crisp surface shading detail.
    pub min_shading_gradient_energy: f32,
}

impl Default for GameplayAuditOptions {
    fn default() -> Self {
        Self {
            camera_distance: 12.0,
            fov_deg: 45.0,
            elevation_deg: 18.0,
            size: DEFAULT_AUDIT_SIZE,
            angles: vec![
                GameplayAuditAngle::Front,
                GameplayAuditAngle::ThreeQuarter,
                GameplayAuditAngle::Side,
            ],
            shading: None,
            focal_roles: vec![
                "head".into(),
                "helmet".into(),
                "weapon".into(),
                "shoulders".into(),
                "crest".into(),
                "top".into(),
                "details".into(),
                "stamped_details".into(),
            ],
            body_roles: vec![
                "torso".into(),
                "body".into(),
                "chest".into(),
                "legs".into(),
                "base".into(),
                "bottom".into(),
            ],
            min_silhouette_coverage: 0.008,
            min_distinctiveness: 1.28,
            min_role_value_contrast: 0.08,
            min_shading_gradient_energy: 0.020,
        }
    }
}

impl GameplayAuditOptions {
    /// Preset matching a third-person action/MMO camera at 12 m distance.
    pub fn third_person_12m() -> Self {
        Self::default()
    }

    /// Preset matching an isometric / ARPG camera at 16 m distance and 35° elevation.
    pub fn isometric_16m() -> Self {
        Self {
            camera_distance: 16.0,
            fov_deg: 40.0,
            elevation_deg: 35.0,
            ..Self::default()
        }
    }
}

/// Actionable readability diagnostic emitted by [`audit_gameplay_readability`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReadabilityWarning {
    pub code: String,
    pub severity: String,
    pub message: String,
    pub metric_value: f32,
    pub threshold: f32,
}

/// Per-view perceptual metrics from a single gameplay camera angle.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GameplayViewMetrics {
    pub view: String,
    pub width: u32,
    pub height: u32,
    pub foreground_pixels: usize,
    pub silhouette_coverage: f32,
    pub bbox_width_px: u32,
    pub bbox_height_px: u32,
    pub aspect_ratio: f32,
    pub perimeter_px: f32,
    pub isoperimetric_complexity: f32,
    pub negative_space_pockets: usize,
    pub distinctiveness_score: f32,
    pub mean_foreground_luminance: f32,
    pub luminance_std_dev: f32,
    pub sobel_gradient_energy: f32,
    pub role_mean_luminance: BTreeMap<String, f32>,
}

/// Actionable geometric/shading visual defect detected by [`audit_mesh_visual_defects`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct VisualDefectItem {
    pub code: String,
    pub severity: String,
    pub message: String,
    pub fix_hint: String,
    pub metric_value: f32,
    pub threshold: f32,
}

/// Deterministic geometric/shading auto-critique report catching common lookdev defects
/// (faceted curved armor, floating detached shells, high-frequency staircasing ripples).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct VisualDefectReport {
    pub curved_flat_edge_fraction: f32,
    pub connected_shell_count: usize,
    pub floating_shell_count: usize,
    pub max_shell_gap_m: f32,
    pub surface_ripple_score: f32,
    pub defects: Vec<VisualDefectItem>,
    pub clean: bool,
}

/// Complete perceptual gameplay-camera readability audit report.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GameplayReadabilityReport {
    pub camera_distance: f32,
    pub fov_deg: f32,
    pub elevation_deg: f32,
    pub size: u32,
    pub views: Vec<GameplayViewMetrics>,
    pub mean_silhouette_coverage: f32,
    pub mean_aspect_ratio: f32,
    pub mean_isoperimetric_complexity: f32,
    pub mean_distinctiveness: f32,
    pub total_negative_space_pockets: usize,
    pub focal_vs_body_luminance_contrast: f32,
    pub role_luminances: BTreeMap<String, f32>,
    pub mean_sobel_gradient_energy: f32,
    pub overall_readability_score: f32,
    pub passed: bool,
    pub warnings: Vec<ReadabilityWarning>,
    pub visual_defects: VisualDefectReport,
}

/// Deterministic pixel-level visual regression report produced by [`compare_renders_png`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct VisualDiffReport {
    pub width: u32,
    pub height: u32,
    pub pixel_count: usize,
    pub mse: f64,
    pub rmse: f64,
    /// Peak Signal-to-Noise Ratio in dB (`f64::INFINITY` when `mse == 0.0`).
    #[serde(serialize_with = "serialize_psnr")]
    pub psnr_db: f64,
    pub identical: bool,
    /// Mean windowed 8×8 structural similarity index in `[-1.0, 1.0]` (`1.0` when identical).
    pub ssim: f64,
    pub changed_pixel_count: usize,
    pub changed_pixel_fraction: f64,
    pub max_channel_delta: u8,
    /// Per-pixel visual diff heatmap encoded as an RGBA8 PNG.
    #[serde(skip_serializing)]
    pub heatmap_png: Vec<u8>,
}

fn serialize_psnr<S>(val: &f64, serializer: S) -> std::result::Result<S::Ok, S::Error>
where
    S: serde::Serializer,
{
    if val.is_infinite() {
        serializer.serialize_str("inf")
    } else {
        serializer.serialize_f64(*val)
    }
}

#[derive(Clone, Copy)]
struct AuditBasis {
    right: [f32; 3],
    up: [f32; 3],
    fwd: [f32; 3],
}

fn vec_sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn vec_dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn vec_cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn vec_normalize(v: [f32; 3]) -> [f32; 3] {
    let len = vec_dot(v, v).sqrt();
    if len <= 1e-12 {
        [0.0, 0.0, 1.0]
    } else {
        [v[0] / len, v[1] / len, v[2] / len]
    }
}

fn basis_from_eye_target(eye: [f32; 3], target: [f32; 3]) -> AuditBasis {
    // Matches `rasterizer.rs::basis_from_direction(eye - target)` where `fwd` points from target toward camera.
    let fwd = vec_normalize(vec_sub(eye, target));
    let world_up = if fwd[2].abs() > 0.99 {
        [0.0, 1.0, 0.0]
    } else {
        [0.0, 0.0, 1.0]
    };
    let right = vec_normalize(vec_cross(world_up, fwd));
    let up = vec_normalize(vec_cross(fwd, right));
    AuditBasis { right, up, fwd }
}

fn decode_png_rgba(png_bytes: &[u8]) -> std::result::Result<(u32, u32, Vec<u8>), String> {
    let mut decoder = png::Decoder::new(Cursor::new(png_bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder
        .read_info()
        .map_err(|e| format!("failed to decode PNG header: {e}"))?;
    let buf_len = reader
        .output_buffer_size()
        .ok_or_else(|| "PNG output buffer size overflow".to_owned())?;
    let mut buf = vec![0u8; buf_len];
    let info = reader
        .next_frame(&mut buf)
        .map_err(|e| format!("failed to decode PNG frame: {e}"))?;
    let raw = &buf[..info.buffer_size()];
    let w = info.width;
    let h = info.height;
    let px_count = (w as usize) * (h as usize);
    let rgba = match info.color_type {
        png::ColorType::Rgba => raw.to_vec(),
        png::ColorType::Rgb => {
            let mut out = Vec::with_capacity(px_count * 4);
            for chunk in raw.as_chunks::<3>().0 {
                out.extend_from_slice(&[chunk[0], chunk[1], chunk[2], 255]);
            }
            out
        }
        png::ColorType::GrayscaleAlpha => {
            let mut out = Vec::with_capacity(px_count * 4);
            for chunk in raw.as_chunks::<2>().0 {
                out.extend_from_slice(&[chunk[0], chunk[0], chunk[0], chunk[1]]);
            }
            out
        }
        png::ColorType::Grayscale => {
            let mut out = Vec::with_capacity(px_count * 4);
            for &g in raw {
                out.extend_from_slice(&[g, g, g, 255]);
            }
            out
        }
        other => return Err(format!("unsupported decoded PNG color type {other:?}")),
    };
    Ok((w, h, rgba))
}

fn encode_png_rgba(w: u32, h: u32, rgba: &[u8]) -> std::result::Result<Vec<u8>, String> {
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, w, h);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder
            .write_header()
            .map_err(|e| format!("PNG header encode error: {e}"))?;
        writer
            .write_image_data(rgba)
            .map_err(|e| format!("PNG data encode error: {e}"))?;
    }
    Ok(out)
}

fn pixel_luma(rgba: &[u8], idx: usize) -> f32 {
    let base = idx * 4;
    let r = f32::from(rgba[base]) / 255.0;
    let g = f32::from(rgba[base + 1]) / 255.0;
    let b = f32::from(rgba[base + 2]) / 255.0;
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

/// Deterministic software perspective FaceId z-buffer matching `rasterizer.rs` camera math.
fn rasterize_face_id_mask(
    mesh: &PolyMesh,
    eye: [f32; 3],
    target: [f32; 3],
    size: u32,
) -> Vec<Option<FaceId>> {
    let w = size as usize;
    let h = size as usize;
    let mut face_buf = vec![None; w * h];
    let mut depth_buf = vec![f32::NEG_INFINITY; w * h];

    let basis = basis_from_eye_target(eye, target);
    let cam_dist = vec_dot(vec_sub(eye, target), vec_sub(eye, target))
        .sqrt()
        .max(1e-4);
    let half_fov = 0.5 * RASTERIZER_FOV_Y_DEG.to_radians();
    let focal_px = 0.5 * (h as f32) / half_fov.tan();
    let near = (cam_dist * 0.01).max(1e-4);
    let cx = 0.5 * (w as f32);
    let cy = 0.5 * (h as f32);

    let project = |p: [f32; 3]| -> Option<[f32; 3]> {
        let d = vec_sub(p, target);
        let u = vec_dot(d, basis.right);
        let v = vec_dot(d, basis.up);
        let z = vec_dot(d, basis.fwd);
        let depth = cam_dist - z;
        if depth <= near {
            return None;
        }
        let sx = cx + u * (focal_px / depth);
        let sy = cy - v * (focal_px / depth);
        Some([sx, sy, z])
    };

    for (&fid, face) in &mesh.faces {
        let Ok(tris) = face_triangles(mesh, face) else {
            continue;
        };
        for tri in tris {
            let (Some(&p0), Some(&p1), Some(&p2)) = (
                mesh.vertices.get(&face.vertices[tri[0]]),
                mesh.vertices.get(&face.vertices[tri[1]]),
                mesh.vertices.get(&face.vertices[tri[2]]),
            ) else {
                continue;
            };
            let (Some(s0), Some(s1), Some(s2)) = (project(p0), project(p1), project(p2)) else {
                continue;
            };
            let area = (s1[0] - s0[0]) * (s2[1] - s0[1]) - (s2[0] - s0[0]) * (s1[1] - s0[1]);
            if area.abs() < 1e-6 {
                continue;
            }
            let inv_area = 1.0 / area;

            let min_x = s0[0].min(s1[0]).min(s2[0]).floor().max(0.0) as usize;
            let max_x = s0[0]
                .max(s1[0])
                .max(s2[0])
                .ceil()
                .min((w.saturating_sub(1)) as f32) as usize;
            let min_y = s0[1].min(s1[1]).min(s2[1]).floor().max(0.0) as usize;
            let max_y = s0[1]
                .max(s1[1])
                .max(s2[1])
                .ceil()
                .min((h.saturating_sub(1)) as f32) as usize;

            for py in min_y..=max_y {
                let fy = py as f32 + 0.5;
                for px in min_x..=max_x {
                    let fx = px as f32 + 0.5;
                    let w0 = ((s1[0] - fx) * (s2[1] - fy) - (s2[0] - fx) * (s1[1] - fy)) * inv_area;
                    let w1 = ((s2[0] - fx) * (s0[1] - fy) - (s0[0] - fx) * (s2[1] - fy)) * inv_area;
                    let w2 = 1.0 - w0 - w1;
                    if w0 >= -1e-4 && w1 >= -1e-4 && w2 >= -1e-4 {
                        let z = w0 * s0[2] + w1 * s1[2] + w2 * s2[2];
                        let idx = py * w + px;
                        if z > depth_buf[idx] {
                            depth_buf[idx] = z;
                            face_buf[idx] = Some(fid);
                        }
                    }
                }
            }
        }
    }

    face_buf
}

/// Counts interior enclosed holes + deep concave silhouette pockets within the foreground bbox.
fn count_negative_space_pockets(
    fg: &[bool],
    w: usize,
    min_x: usize,
    max_x: usize,
    min_y: usize,
    max_y: usize,
) -> usize {
    if min_x >= max_x || min_y >= max_y {
        return 0;
    }
    let bw = max_x - min_x + 1;
    let bh = max_y - min_y + 1;
    if bw < 3 || bh < 3 {
        return 0;
    }

    // 1. Enclosed interior holes (background components inside bbox NOT touching bbox border).
    let mut visited = vec![false; bw * bh];
    let mut holes = 0usize;

    // 2. Concave bay pixels: background pixels that lie strictly between foreground pixels
    //    either horizontally on their row OR vertically on their column.
    let mut row_min = vec![usize::MAX; bh];
    let mut row_max = vec![0usize; bh];
    let mut col_min = vec![usize::MAX; bw];
    let mut col_max = vec![0usize; bw];
    for ly in 0..bh {
        for lx in 0..bw {
            if fg[(min_y + ly) * w + (min_x + lx)] {
                row_min[ly] = row_min[ly].min(lx);
                row_max[ly] = row_max[ly].max(lx);
                col_min[lx] = col_min[lx].min(ly);
                col_max[lx] = col_max[lx].max(ly);
            }
        }
    }

    let mut bay_mask = vec![false; bw * bh];
    for ly in 0..bh {
        for lx in 0..bw {
            if !fg[(min_y + ly) * w + (min_x + lx)] {
                let in_row_span = row_min[ly] < row_max[ly] && lx > row_min[ly] && lx < row_max[ly];
                let in_col_span = col_min[lx] < col_max[lx] && ly > col_min[lx] && ly < col_max[lx];
                if in_row_span || in_col_span {
                    bay_mask[ly * bw + lx] = true;
                }
            }
        }
    }

    let mut queue = VecDeque::new();
    for ly in 0..bh {
        for lx in 0..bw {
            let idx = ly * bw + lx;
            if visited[idx] || fg[(min_y + ly) * w + (min_x + lx)] {
                continue;
            }
            let mut touches_border = false;
            let mut area = 0usize;
            visited[idx] = true;
            queue.push_back((lx, ly));
            while let Some((cx, cy)) = queue.pop_front() {
                area += 1;
                if cx == 0 || cy == 0 || cx + 1 == bw || cy + 1 == bh {
                    touches_border = true;
                }
                for (dx, dy) in [(-1isize, 0isize), (1, 0), (0, -1), (0, 1)] {
                    let nx = cx as isize + dx;
                    let ny = cy as isize + dy;
                    if nx >= 0 && ny >= 0 && (nx as usize) < bw && (ny as usize) < bh {
                        let ux = nx as usize;
                        let uy = ny as usize;
                        let nidx = uy * bw + ux;
                        if !visited[nidx] && !fg[(min_y + uy) * w + (min_x + ux)] {
                            visited[nidx] = true;
                            queue.push_back((ux, uy));
                        }
                    }
                }
            }
            if !touches_border && area >= 2 {
                holes += 1;
            }
        }
    }

    // Count distinct non-trivial concave bay components (each >= 4 px) representing arm/leg/weapon gaps.
    let mut bay_visited = vec![false; bw * bh];
    let mut concave_pockets = 0usize;
    for ly in 0..bh {
        for lx in 0..bw {
            let idx = ly * bw + lx;
            if !bay_mask[idx] || bay_visited[idx] {
                continue;
            }
            let mut area = 0usize;
            bay_visited[idx] = true;
            queue.push_back((lx, ly));
            while let Some((cx, cy)) = queue.pop_front() {
                area += 1;
                for (dx, dy) in [(-1isize, 0isize), (1, 0), (0, -1), (0, 1)] {
                    let nx = cx as isize + dx;
                    let ny = cy as isize + dy;
                    if nx >= 0 && ny >= 0 && (nx as usize) < bw && (ny as usize) < bh {
                        let ux = nx as usize;
                        let uy = ny as usize;
                        let nidx = uy * bw + ux;
                        if bay_mask[nidx] && !bay_visited[nidx] {
                            bay_visited[nidx] = true;
                            queue.push_back((ux, uy));
                        }
                    }
                }
            }
            if area >= 4 {
                concave_pockets += 1;
            }
        }
    }

    holes + concave_pockets
}

/// Deterministically audit a [`PolyMesh`] for common visual-craft defects:
/// - Curved surfaces accidentally left flat-shaded (`flat_shaded_curved_surface`)
/// - Detached floating sub-shells (`disconnected_floating_shell`)
/// - High-frequency normal-reversal staircasing ripples (`surface_staircasing_ripples`)
pub fn audit_mesh_visual_defects(mesh: &PolyMesh) -> VisualDefectReport {
    use mesh_model::{FaceShading, VertexId};

    if mesh.faces.is_empty() || mesh.vertices.is_empty() {
        return VisualDefectReport {
            clean: true,
            ..VisualDefectReport::default()
        };
    }

    // 1. Precompute geometric face normals, centroids, and edge -> incident faces map.
    let mut face_normals: BTreeMap<FaceId, [f64; 3]> = BTreeMap::new();
    let mut face_centroids: BTreeMap<FaceId, [f64; 3]> = BTreeMap::new();
    let mut edge_faces: BTreeMap<(VertexId, VertexId), Vec<FaceId>> = BTreeMap::new();
    let mut vert_faces: BTreeMap<VertexId, Vec<FaceId>> = BTreeMap::new();

    for (&fid, face) in &mesh.faces {
        if face.vertices.len() < 3 {
            continue;
        }
        let mut c = [0.0_f64; 3];
        let mut pts = Vec::with_capacity(face.vertices.len());
        for &vid in &face.vertices {
            if let Some(&p) = mesh.vertices.get(&vid) {
                let p64 = [f64::from(p[0]), f64::from(p[1]), f64::from(p[2])];
                c[0] += p64[0];
                c[1] += p64[1];
                c[2] += p64[2];
                pts.push(p64);
                vert_faces.entry(vid).or_default().push(fid);
            }
        }
        if pts.len() < 3 {
            continue;
        }
        let inv = 1.0 / pts.len() as f64;
        face_centroids.insert(fid, [c[0] * inv, c[1] * inv, c[2] * inv]);

        // Newell normal for arbitrary n-gon / triangle.
        let mut n = [0.0_f64; 3];
        for i in 0..pts.len() {
            let a = pts[i];
            let b = pts[(i + 1) % pts.len()];
            n[0] += (a[1] - b[1]) * (a[2] + b[2]);
            n[1] += (a[2] - b[2]) * (a[0] + b[0]);
            n[2] += (a[0] - b[0]) * (a[1] + b[1]);
        }
        let n_len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        if n_len.is_finite() && n_len > 1e-12 {
            face_normals.insert(fid, [n[0] / n_len, n[1] / n_len, n[2] / n_len]);
        }

        for i in 0..face.vertices.len() {
            let u = face.vertices[i];
            let v = face.vertices[(i + 1) % face.vertices.len()];
            let key = if u <= v { (u, v) } else { (v, u) };
            edge_faces.entry(key).or_default().push(fid);
        }
    }

    // 2. Curved flat-shading + concavity-reversal ripple metrics across interior edges.
    let mut curved_edges = 0usize;
    let mut curved_flat_edges = 0usize;
    let mut smooth_edges = 0usize;
    let mut face_edge_signs: BTreeMap<FaceId, (usize, usize)> = BTreeMap::new();

    for ((u, v), inc) in &edge_faces {
        if inc.len() != 2 {
            continue;
        }
        let f0 = inc[0];
        let f1 = inc[1];
        let (Some(&n0), Some(&n1)) = (face_normals.get(&f0), face_normals.get(&f1)) else {
            continue;
        };
        let dot = (n0[0] * n1[0] + n0[1] * n1[1] + n0[2] * n1[2]).clamp(-1.0, 1.0);
        let deg = dot.acos().to_degrees();
        let s0 = mesh.faces[&f0].shading;
        let s1 = mesh.faces[&f1].shading;

        if (6.0..=55.0).contains(&deg) {
            curved_edges += 1;
            if s0 == FaceShading::Flat || s1 == FaceShading::Flat {
                curved_flat_edges += 1;
            }
        }
        if s0 == FaceShading::Smooth && s1 == FaceShading::Smooth && deg < 75.0 {
            smooth_edges += 1;
            if deg >= 14.0
                && let (Some(&c0), Some(&c1), Some(&pu), Some(&pv)) = (
                    face_centroids.get(&f0),
                    face_centroids.get(&f1),
                    mesh.vertices.get(u),
                    mesh.vertices.get(v),
                )
            {
                let _ = (pu, pv);
                // Positive dot(c1 - c0, n0) => concave crease; negative => convex ridge.
                let dc = [c1[0] - c0[0], c1[1] - c0[1], c1[2] - c0[2]];
                let sign = dc[0] * n0[0] + dc[1] * n0[1] + dc[2] * n0[2];
                for fid in [f0, f1] {
                    let entry = face_edge_signs.entry(fid).or_insert((0, 0));
                    if sign > 1e-6 {
                        entry.0 += 1;
                    } else if sign < -1e-6 {
                        entry.1 += 1;
                    }
                }
            }
        }
    }

    let curved_flat_edge_fraction = if curved_edges > 0 {
        (curved_flat_edges as f32) / (curved_edges as f32)
    } else {
        0.0
    };
    let oscillating_faces = face_edge_signs
        .values()
        .filter(|&&(concave, convex)| concave > 0 && convex > 0)
        .count();
    let surface_ripple_score = if smooth_edges >= 24 && !mesh.faces.is_empty() {
        (oscillating_faces as f32) / (mesh.faces.len() as f32)
    } else {
        0.0
    };

    // 3. Connected-component shell gap check (catches floating armor/attachments).
    let mut visited: BTreeSet<FaceId> = BTreeSet::new();
    let mut shells: Vec<(usize, [f32; 3], [f32; 3])> = Vec::new();
    for &start_fid in mesh.faces.keys() {
        if !visited.insert(start_fid) {
            continue;
        }
        let mut stack = vec![start_fid];
        let mut face_count = 0usize;
        let mut lo = [f32::INFINITY; 3];
        let mut hi = [f32::NEG_INFINITY; 3];
        while let Some(fid) = stack.pop() {
            face_count += 1;
            if let Some(face) = mesh.faces.get(&fid) {
                for &vid in &face.vertices {
                    if let Some(&p) = mesh.vertices.get(&vid) {
                        for k in 0..3 {
                            lo[k] = lo[k].min(p[k]);
                            hi[k] = hi[k].max(p[k]);
                        }
                    }
                    if let Some(nbs) = vert_faces.get(&vid) {
                        for &nf in nbs {
                            if visited.insert(nf) {
                                stack.push(nf);
                            }
                        }
                    }
                }
            }
        }
        if lo[0].is_finite() {
            shells.push((face_count, lo, hi));
        }
    }

    let connected_shell_count = shells.len();
    let mut floating_shell_count = 0usize;
    let mut max_shell_gap_m = 0.0_f32;
    if shells.len() > 1 {
        let primary_idx = shells
            .iter()
            .enumerate()
            .max_by_key(|(_, (cnt, _, _))| *cnt)
            .map_or(0, |(idx, _)| idx);
        let (_, p_lo, p_hi) = shells[primary_idx];
        for (idx, (_, s_lo, s_hi)) in shells.iter().enumerate() {
            if idx == primary_idx {
                continue;
            }
            let mut gap_sq = 0.0_f32;
            for k in 0..3 {
                let g = if s_hi[k] < p_lo[k] {
                    p_lo[k] - s_hi[k]
                } else if p_hi[k] < s_lo[k] {
                    s_lo[k] - p_hi[k]
                } else {
                    0.0
                };
                gap_sq += g * g;
            }
            let gap = gap_sq.sqrt();
            if gap > max_shell_gap_m {
                max_shell_gap_m = gap;
            }
            if gap > 0.025 {
                floating_shell_count += 1;
            }
        }
    }

    let mut defects = Vec::new();
    if curved_edges >= 24 && curved_flat_edge_fraction > 0.35 {
        defects.push(VisualDefectItem {
            code: "flat_shaded_curved_surface".into(),
            severity: "warning".into(),
            message: format!(
                "{:.1}% of curved edges ({curved_flat_edges}/{curved_edges}) are flat-shaded",
                curved_flat_edge_fraction * 100.0
            ),
            fix_hint: "Run set_auto_smooth(angle_deg=55.0) before export or preserve smooth GLB vertex normals.".into(),
            metric_value: curved_flat_edge_fraction,
            threshold: 0.35,
        });
    }
    if floating_shell_count > 0 {
        defects.push(VisualDefectItem {
            code: "disconnected_floating_shell".into(),
            severity: "warning".into(),
            message: format!(
                "{floating_shell_count} detached shell(s) float up to {:.3}m from the primary body",
                max_shell_gap_m
            ),
            fix_hint: "Re-seat attachments closer to the parent body and run fit_equipment before compose_character.".into(),
            metric_value: max_shell_gap_m,
            threshold: 0.025,
        });
    }
    if surface_ripple_score > 0.22 {
        defects.push(VisualDefectItem {
            code: "surface_staircasing_ripples".into(),
            severity: "info".into(),
            message: format!(
                "High-frequency concave/convex surface ripples detected ({:.1}% of faces)",
                surface_ripple_score * 100.0
            ),
            fix_hint: "Increase character base smoothing/resolution or run sculpt_stroke(brush='smooth') along limbs.".into(),
            metric_value: surface_ripple_score,
            threshold: 0.22,
        });
    }

    let clean = defects.is_empty();
    VisualDefectReport {
        curved_flat_edge_fraction,
        connected_shell_count,
        floating_shell_count,
        max_shell_gap_m,
        surface_ripple_score,
        defects,
        clean,
    }
}

/// Evaluate perceptual readability of `mesh` from gameplay camera distances/FOVs.
pub fn audit_gameplay_readability(
    mesh: &PolyMesh,
    materials: &BTreeMap<u32, Material>,
    textures: &BTreeMap<String, Vec<u8>>,
    role_faces: &BTreeMap<String, Vec<FaceId>>,
    options: &GameplayAuditOptions,
) -> Result<GameplayReadabilityReport> {
    if mesh.faces.is_empty() || mesh.vertices.is_empty() {
        return Err("audit_gameplay_readability requires a non-empty mesh".into());
    }
    if !options.camera_distance.is_finite() || options.camera_distance <= 0.0 {
        return Err("GameplayAuditOptions::camera_distance must be finite and positive".into());
    }
    if !options.fov_deg.is_finite() || !(10.0..=120.0).contains(&options.fov_deg) {
        return Err("GameplayAuditOptions::fov_deg must be in 10..=120".into());
    }
    if !options.elevation_deg.is_finite() || !(-80.0..=80.0).contains(&options.elevation_deg) {
        return Err("GameplayAuditOptions::elevation_deg must be in -80..=80".into());
    }

    let size = options.size.clamp(MIN_AUDIT_SIZE, MAX_AUDIT_SIZE);
    let angles = if options.angles.is_empty() {
        vec![
            GameplayAuditAngle::Front,
            GameplayAuditAngle::ThreeQuarter,
            GameplayAuditAngle::Side,
        ]
    } else {
        options.angles.clone()
    };

    let (bmin, bmax) = mesh_bounds(mesh).ok_or("failed to compute mesh bounds")?;
    let center = [
        0.5 * (bmin[0] + bmax[0]),
        0.5 * (bmin[1] + bmax[1]),
        0.5 * (bmin[2] + bmax[2]),
    ];

    // Map caller's (camera_distance, fov_deg) onto rasterizer.rs's 35° perspective FOV so
    // the rendered screen-space footprint matches the exact requested gameplay distance & FOV.
    let fov_scale = (0.5 * options.fov_deg.to_radians()).tan()
        / (0.5 * RASTERIZER_FOV_Y_DEG.to_radians()).tan();
    let effective_dist = (options.camera_distance * fov_scale).max(0.25);

    let shading = options
        .shading
        .unwrap_or(if !materials.is_empty() || !textures.is_empty() {
            ShadingMode::Material
        } else {
            ShadingMode::Clay
        });
    let render_mats = render_materials_from_pbr(materials);

    // Build reverse lookup: FaceId -> sorted normalized role names (without leading '$').
    let mut face_to_roles: BTreeMap<FaceId, Vec<String>> = BTreeMap::new();
    for (raw_role, fids) in role_faces {
        let clean = raw_role.trim_start_matches('$').to_ascii_lowercase();
        if clean.is_empty() {
            continue;
        }
        for &fid in fids {
            face_to_roles.entry(fid).or_default().push(clean.clone());
        }
    }
    for roles in face_to_roles.values_mut() {
        roles.sort();
        roles.dedup();
    }

    let elev_rad = options.elevation_deg.to_radians();
    let cos_el = elev_rad.cos();
    let sin_el = elev_rad.sin();

    let mut view_metrics = Vec::with_capacity(angles.len());
    let mut agg_role_luma: BTreeMap<String, (f64, usize)> = BTreeMap::new();
    let mut top_band_luma_sum = 0.0f64;
    let mut top_band_count = 0usize;
    let mut bot_band_luma_sum = 0.0f64;
    let mut bot_band_count = 0usize;

    for angle in angles {
        let az_rad = angle.azimuth_deg().to_radians();
        // Azimuth 0° places camera at -Y looking toward +Y (front view in Z-up).
        let dir = [az_rad.sin() * cos_el, -az_rad.cos() * cos_el, sin_el];
        let eye = [
            center[0] + dir[0] * effective_dist,
            center[1] + dir[1] * effective_dist,
            center[2] + dir[2] * effective_dist,
        ];

        let rendered = render_png(
            mesh,
            &RenderOptions {
                view: CameraView::ThreeQuarter,
                size,
                wireframe: false,
                annotate: false,
                labels: false,
                shading,
                materials: &render_mats,
                pbr_materials: materials,
                embedded_textures: textures,
                role_labels: &[],
                aa: false,
                ao: true,
                perspective: true,
                section_plane: None,
                camera: CameraOverride {
                    camera_eye: Some(eye),
                    camera_target: Some(center),
                    ..CameraOverride::default()
                },
                overlays: OverlayFlags::default(),
                overlay_data: RenderOverlayData::default(),
            },
        )?;

        let (w_u32, h_u32, rgba) = decode_png_rgba(&rendered.png_bytes)?;
        let w = w_u32 as usize;
        let h = h_u32 as usize;
        let face_mask = rasterize_face_id_mask(mesh, eye, center, size);
        let fg: Vec<bool> = face_mask.iter().map(Option::is_some).collect();

        let mut fg_count = 0usize;
        let mut min_x = w;
        let mut max_x = 0usize;
        let mut min_y = h;
        let mut max_y = 0usize;
        let mut luma_sum = 0.0f64;
        let mut luma_sq_sum = 0.0f64;
        let mut view_role_luma: BTreeMap<String, (f64, usize)> = BTreeMap::new();

        for y in 0..h {
            for x in 0..w {
                let idx = y * w + x;
                if let Some(fid) = face_mask[idx] {
                    fg_count += 1;
                    min_x = min_x.min(x);
                    max_x = max_x.max(x);
                    min_y = min_y.min(y);
                    max_y = max_y.max(y);
                    let lum = f64::from(pixel_luma(&rgba, idx));
                    luma_sum += lum;
                    luma_sq_sum += lum * lum;
                    if let Some(rnames) = face_to_roles.get(&fid) {
                        for rname in rnames {
                            let entry = view_role_luma.entry(rname.clone()).or_insert((0.0, 0));
                            entry.0 += lum;
                            entry.1 += 1;
                            let agg = agg_role_luma.entry(rname.clone()).or_insert((0.0, 0));
                            agg.0 += lum;
                            agg.1 += 1;
                        }
                    }
                }
            }
        }

        let total_px = (w * h).max(1) as f32;
        let coverage = (fg_count as f32) / total_px;
        let (bbox_w, bbox_h, aspect_ratio) = if fg_count > 0 {
            let bw = (max_x - min_x + 1) as u32;
            let bh = (max_y - min_y + 1) as u32;
            (bw, bh, (bw as f32) / (bh.max(1) as f32))
        } else {
            (0, 0, 0.0)
        };

        // Top-third vs bottom-two-thirds fallback luminance bands for meshes without semantic roles.
        if fg_count > 0 && max_y > min_y {
            let split_y = min_y + (max_y - min_y) / 3;
            for y in min_y..=max_y {
                for x in min_x..=max_x {
                    let idx = y * w + x;
                    if fg[idx] {
                        let lum = f64::from(pixel_luma(&rgba, idx));
                        if y <= split_y {
                            top_band_luma_sum += lum;
                            top_band_count += 1;
                        } else {
                            bot_band_luma_sum += lum;
                            bot_band_count += 1;
                        }
                    }
                }
            }
        }

        // 4-connected boundary edge perimeter count.
        let mut perimeter_edges = 0usize;
        for y in 0..h {
            for x in 0..w {
                if !fg[y * w + x] {
                    continue;
                }
                if x == 0 || !fg[y * w + (x - 1)] {
                    perimeter_edges += 1;
                }
                if x + 1 == w || !fg[y * w + (x + 1)] {
                    perimeter_edges += 1;
                }
                if y == 0 || !fg[(y - 1) * w + x] {
                    perimeter_edges += 1;
                }
                if y + 1 == h || !fg[(y + 1) * w + x] {
                    perimeter_edges += 1;
                }
            }
        }
        let perimeter_px = perimeter_edges as f32;
        let isoperimetric = if fg_count > 0 {
            (perimeter_px * perimeter_px) / (4.0 * std::f32::consts::PI * (fg_count as f32))
        } else {
            0.0
        };

        let neg_pockets = if fg_count > 0 {
            count_negative_space_pockets(&fg, w, min_x, max_x, min_y, max_y)
        } else {
            0
        };
        let distinctiveness = if fg_count > 0 {
            let rect_area = (bbox_w.max(1) as f32) * (bbox_h.max(1) as f32);
            let rect_perim = 2.0 * ((bbox_w.max(1) + bbox_h.max(1)) as f32);
            let rect_iso = (rect_perim * rect_perim) / (4.0 * std::f32::consts::PI * rect_area);
            let norm_iso = isoperimetric / rect_iso.max(1e-6);
            let fill_sparsity = rect_area / (fg_count as f32);
            0.5 * norm_iso + 0.5 * fill_sparsity + 0.35 * (neg_pockets as f32)
        } else {
            0.0
        };

        // Interior Sobel gradient energy (only pixels whose full 3x3 neighborhood is foreground).
        let mut sobel_sum = 0.0f64;
        let mut sobel_count = 0usize;
        if w >= 3 && h >= 3 {
            for y in 1..(h - 1) {
                for x in 1..(w - 1) {
                    let mut all_fg = true;
                    for dy in -1isize..=1 {
                        for dx in -1isize..=1 {
                            if !fg[((y as isize + dy) as usize) * w + ((x as isize + dx) as usize)]
                            {
                                all_fg = false;
                                break;
                            }
                        }
                        if !all_fg {
                            break;
                        }
                    }
                    if !all_fg {
                        continue;
                    }
                    let l = |ox: isize, oy: isize| -> f64 {
                        f64::from(pixel_luma(
                            &rgba,
                            ((y as isize + oy) as usize) * w + ((x as isize + ox) as usize),
                        ))
                    };
                    let gx =
                        -l(-1, -1) + l(1, -1) - 2.0 * l(-1, 0) + 2.0 * l(1, 0) - l(-1, 1) + l(1, 1);
                    let gy =
                        -l(-1, -1) - 2.0 * l(0, -1) - l(1, -1) + l(-1, 1) + 2.0 * l(0, 1) + l(1, 1);
                    // Normalize by 4.0 * sqrt(2) max Sobel magnitude.
                    let mag = (gx * gx + gy * gy).sqrt() / (4.0 * std::f64::consts::SQRT_2);
                    sobel_sum += mag;
                    sobel_count += 1;
                }
            }
        }
        let sobel_energy = if sobel_count > 0 {
            (sobel_sum / (sobel_count as f64)) as f32
        } else {
            0.0
        };

        let mean_luma = if fg_count > 0 {
            (luma_sum / (fg_count as f64)) as f32
        } else {
            0.0
        };
        let luma_std = if fg_count > 0 {
            let var =
                (luma_sq_sum / (fg_count as f64)) - f64::from(mean_luma) * f64::from(mean_luma);
            var.max(0.0).sqrt() as f32
        } else {
            0.0
        };

        let role_mean_luminance: BTreeMap<String, f32> = view_role_luma
            .into_iter()
            .filter_map(|(k, (s, c))| (c > 0).then_some((k, (s / (c as f64)) as f32)))
            .collect();

        view_metrics.push(GameplayViewMetrics {
            view: angle.as_str().to_owned(),
            width: w_u32,
            height: h_u32,
            foreground_pixels: fg_count,
            silhouette_coverage: coverage,
            bbox_width_px: bbox_w,
            bbox_height_px: bbox_h,
            aspect_ratio,
            perimeter_px,
            isoperimetric_complexity: isoperimetric,
            negative_space_pockets: neg_pockets,
            distinctiveness_score: distinctiveness,
            mean_foreground_luminance: mean_luma,
            luminance_std_dev: luma_std,
            sobel_gradient_energy: sobel_energy,
            role_mean_luminance,
        });
    }

    let n_views = view_metrics.len().max(1) as f32;
    let mean_coverage = view_metrics
        .iter()
        .map(|v| v.silhouette_coverage)
        .sum::<f32>()
        / n_views;
    let mean_aspect = view_metrics.iter().map(|v| v.aspect_ratio).sum::<f32>() / n_views;
    let mean_iso = view_metrics
        .iter()
        .map(|v| v.isoperimetric_complexity)
        .sum::<f32>()
        / n_views;
    let mean_distinct = view_metrics
        .iter()
        .map(|v| v.distinctiveness_score)
        .sum::<f32>()
        / n_views;
    let total_pockets: usize = view_metrics.iter().map(|v| v.negative_space_pockets).sum();
    let mean_sobel = view_metrics
        .iter()
        .map(|v| v.sobel_gradient_energy)
        .sum::<f32>()
        / n_views;

    let role_luminances: BTreeMap<String, f32> = agg_role_luma
        .into_iter()
        .filter_map(|(k, (s, c))| (c > 0).then_some((k, (s / (c as f64)) as f32)))
        .collect();

    // Compute focal-vs-body role value contrast if matching roles exist, else max role spread,
    // else top-third vs lower-two-thirds vertical luminance contrast.
    let focal_set: BTreeSet<String> = options
        .focal_roles
        .iter()
        .map(|s| s.trim_start_matches('$').to_ascii_lowercase())
        .collect();
    let body_set: BTreeSet<String> = options
        .body_roles
        .iter()
        .map(|s| s.trim_start_matches('$').to_ascii_lowercase())
        .collect();

    let focal_vals: Vec<f32> = role_luminances
        .iter()
        .filter_map(|(k, &v)| focal_set.contains(k).then_some(v))
        .collect();
    let body_vals: Vec<f32> = role_luminances
        .iter()
        .filter_map(|(k, &v)| body_set.contains(k).then_some(v))
        .collect();

    let focal_vs_body_contrast = if !focal_vals.is_empty() && !body_vals.is_empty() {
        let f_mean = focal_vals.iter().sum::<f32>() / (focal_vals.len() as f32);
        let b_mean = body_vals.iter().sum::<f32>() / (body_vals.len() as f32);
        (f_mean - b_mean).abs()
    } else if role_luminances.len() >= 2 {
        let mut lo = f32::INFINITY;
        let mut hi = f32::NEG_INFINITY;
        for &v in role_luminances.values() {
            lo = lo.min(v);
            hi = hi.max(v);
        }
        (hi - lo).max(0.0)
    } else if top_band_count > 0 && bot_band_count > 0 {
        let top_m = (top_band_luma_sum / (top_band_count as f64)) as f32;
        let bot_m = (bot_band_luma_sum / (bot_band_count as f64)) as f32;
        (top_m - bot_m).abs()
    } else {
        0.0
    };

    let mut warnings = Vec::new();
    if mean_coverage < options.min_silhouette_coverage {
        warnings.push(ReadabilityWarning {
            code: "low_silhouette_coverage".into(),
            severity: "warning".into(),
            message: format!(
                "low screen-space silhouette coverage ({:.2}%) at {:.1}m",
                mean_coverage * 100.0,
                options.camera_distance
            ),
            metric_value: mean_coverage,
            threshold: options.min_silhouette_coverage,
        });
    }
    if mean_distinct < options.min_distinctiveness {
        warnings.push(ReadabilityWarning {
            code: "low_silhouette_contrast".into(),
            severity: "warning".into(),
            message: format!(
                "low silhouette contrast at {:.1}m (distinctiveness {:.2} < {:.2})",
                options.camera_distance, mean_distinct, options.min_distinctiveness
            ),
            metric_value: mean_distinct,
            threshold: options.min_distinctiveness,
        });
    }
    if focal_vs_body_contrast < options.min_role_value_contrast {
        warnings.push(ReadabilityWarning {
            code: "flat_value_hierarchy".into(),
            severity: "warning".into(),
            message: format!(
                "flat value hierarchy across focal roles (contrast {:.3} < {:.3})",
                focal_vs_body_contrast, options.min_role_value_contrast
            ),
            metric_value: focal_vs_body_contrast,
            threshold: options.min_role_value_contrast,
        });
    }
    if mean_sobel < options.min_shading_gradient_energy {
        warnings.push(ReadabilityWarning {
            code: "muddy_shading_detail".into(),
            severity: "warning".into(),
            message: format!(
                "muddy/low-frequency shading detail (Sobel energy {:.4} < {:.4})",
                mean_sobel, options.min_shading_gradient_energy
            ),
            metric_value: mean_sobel,
            threshold: options.min_shading_gradient_energy,
        });
    }

    // Deterministic 0..=100 composite readability score.
    let cov_score = (mean_coverage / options.min_silhouette_coverage.max(1e-4)).min(1.0) * 20.0;
    let dist_score = ((mean_distinct - 1.0).max(0.0) / 1.5).min(1.0) * 35.0;
    let contrast_score = (focal_vs_body_contrast / 0.25).min(1.0) * 25.0;
    let sobel_score = (mean_sobel / 0.08).min(1.0) * 20.0;
    let overall_score = (cov_score + dist_score + contrast_score + sobel_score).clamp(0.0, 100.0);

    let visual_defects = audit_mesh_visual_defects(mesh);

    Ok(GameplayReadabilityReport {
        camera_distance: options.camera_distance,
        fov_deg: options.fov_deg,
        elevation_deg: options.elevation_deg,
        size,
        views: view_metrics,
        mean_silhouette_coverage: mean_coverage,
        mean_aspect_ratio: mean_aspect,
        mean_isoperimetric_complexity: mean_iso,
        mean_distinctiveness: mean_distinct,
        total_negative_space_pockets: total_pockets,
        focal_vs_body_luminance_contrast: focal_vs_body_contrast,
        role_luminances,
        mean_sobel_gradient_energy: mean_sobel,
        overall_readability_score: overall_score,
        passed: warnings.is_empty(),
        warnings,
        visual_defects,
    })
}

/// Deterministic perceptual visual diff between two encoded PNG renders.
///
/// Computes RGB MSE/RMSE/PSNR (`f64::INFINITY` when identical), windowed 8×8 luminance SSIM
/// (`1.0` when identical), changed-pixel fraction, and a per-pixel delta heatmap RGBA8 PNG.
pub fn compare_renders_png(
    baseline_png: &[u8],
    candidate_png: &[u8],
) -> std::result::Result<VisualDiffReport, String> {
    let (w1, h1, rgba1) = decode_png_rgba(baseline_png)?;
    let (w2, h2, rgba2) = decode_png_rgba(candidate_png)?;
    if w1 != w2 || h1 != h2 {
        return Err(format!(
            "cannot compare PNG renders with mismatched dimensions ({w1}x{h1} vs {w2}x{h2})"
        ));
    }
    let w = w1 as usize;
    let h = h1 as usize;
    let pixel_count = w * h;
    if pixel_count == 0 {
        return Err("cannot compare empty 0x0 PNG renders".into());
    }

    let mut sq_err_sum = 0.0f64;
    let mut changed_pixels = 0usize;
    let mut max_delta = 0u8;
    let mut luma1 = vec![0.0f64; pixel_count];
    let mut luma2 = vec![0.0f64; pixel_count];
    let mut heatmap = vec![0u8; pixel_count * 4];

    for i in 0..pixel_count {
        let base = i * 4;
        let dr = rgba1[base].abs_diff(rgba2[base]);
        let dg = rgba1[base + 1].abs_diff(rgba2[base + 1]);
        let db = rgba1[base + 2].abs_diff(rgba2[base + 2]);
        let da = rgba1[base + 3].abs_diff(rgba2[base + 3]);
        let px_max = dr.max(dg).max(db).max(da);
        max_delta = max_delta.max(px_max);
        if px_max > 0 {
            changed_pixels += 1;
        }
        sq_err_sum += f64::from(dr) * f64::from(dr)
            + f64::from(dg) * f64::from(dg)
            + f64::from(db) * f64::from(db);

        let y1 = 0.2126 * f64::from(rgba1[base])
            + 0.7152 * f64::from(rgba1[base + 1])
            + 0.0722 * f64::from(rgba1[base + 2]);
        let y2 = 0.2126 * f64::from(rgba2[base])
            + 0.7152 * f64::from(rgba2[base + 1])
            + 0.0722 * f64::from(rgba2[base + 2]);
        luma1[i] = y1;
        luma2[i] = y2;

        // Visual diff heatmap: unchanged pixels show dimmed grayscale baseline; changed pixels
        // ramp from cyan -> yellow -> bright red proportional to amplified channel error.
        if px_max == 0 {
            let g = (y1 * 0.45).round().clamp(0.0, 255.0) as u8;
            heatmap[base] = g;
            heatmap[base + 1] = g;
            heatmap[base + 2] = g;
            heatmap[base + 3] = 255;
        } else {
            let t = (f64::from(px_max) / 64.0).clamp(0.0, 1.0);
            let (hr, hg, hb) = if t < 0.5 {
                let u = t * 2.0;
                ((u * 255.0) as u8, 255u8, ((1.0 - u) * 255.0) as u8)
            } else {
                let u = (t - 0.5) * 2.0;
                (255u8, ((1.0 - u) * 255.0) as u8, 0u8)
            };
            heatmap[base] = hr;
            heatmap[base + 1] = hg;
            heatmap[base + 2] = hb;
            heatmap[base + 3] = 255;
        }
    }

    let mse = sq_err_sum / ((pixel_count as f64) * 3.0);
    let rmse = mse.sqrt();
    let psnr_db = if mse <= 0.0 {
        f64::INFINITY
    } else {
        10.0 * (255.0_f64 * 255.0_f64 / mse).log10()
    };

    // Standard Wang et al. (2004) windowed 8x8 luminance SSIM.
    let c1 = (0.01_f64 * 255.0).powi(2);
    let c2 = (0.03_f64 * 255.0).powi(2);
    let win = 8usize.min(w).min(h).max(1);
    let step = (win / 2).max(1);
    let mut ssim_sum = 0.0f64;
    let mut ssim_windows = 0usize;

    let mut y0 = 0usize;
    while y0 + win <= h {
        let mut x0 = 0usize;
        while x0 + win <= w {
            let n = (win * win) as f64;
            let mut m1 = 0.0f64;
            let mut m2 = 0.0f64;
            for dy in 0..win {
                let row = (y0 + dy) * w + x0;
                for dx in 0..win {
                    m1 += luma1[row + dx];
                    m2 += luma2[row + dx];
                }
            }
            m1 /= n;
            m2 /= n;

            let mut v1 = 0.0f64;
            let mut v2 = 0.0f64;
            let mut cov = 0.0f64;
            for dy in 0..win {
                let row = (y0 + dy) * w + x0;
                for dx in 0..win {
                    let a = luma1[row + dx] - m1;
                    let b = luma2[row + dx] - m2;
                    v1 += a * a;
                    v2 += b * b;
                    cov += a * b;
                }
            }
            v1 /= n;
            v2 /= n;
            cov /= n;

            let num = (2.0 * m1 * m2 + c1) * (2.0 * cov + c2);
            let den = (m1 * m1 + m2 * m2 + c1) * (v1 + v2 + c2);
            ssim_sum += if den.abs() > 1e-12 { num / den } else { 1.0 };
            ssim_windows += 1;
            x0 += step;
        }
        y0 += step;
    }

    let ssim = if max_delta == 0 {
        1.0
    } else if ssim_windows > 0 {
        (ssim_sum / (ssim_windows as f64)).clamp(-1.0, 1.0)
    } else {
        1.0
    };

    let heatmap_png = encode_png_rgba(w1, h1, &heatmap)?;

    Ok(VisualDiffReport {
        width: w1,
        height: h1,
        pixel_count,
        mse,
        rmse,
        psnr_db,
        identical: max_delta == 0,
        ssim,
        changed_pixel_count: changed_pixels,
        changed_pixel_fraction: (changed_pixels as f64) / (pixel_count as f64),
        max_channel_delta: max_delta,
        heatmap_png,
    })
}
