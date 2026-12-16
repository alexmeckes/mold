//! Pure-Rust safe orthographic z-buffer rasterizer producing PNG previews for MCP.
use crate::{Result, protocol::ViewMaterial};
use mesh_model::PolyMesh;
use std::collections::BTreeMap;

pub(crate) const DEFAULT_SIZE: u32 = 512;
pub(crate) const MIN_SIZE: u32 = 64;
pub(crate) const MAX_SIZE: u32 = 2048;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CameraView {
    ThreeQuarter,
    Front,
    Back,
    Left,
    Right,
    Top,
    Bottom,
    QuadSheet,
}

impl CameraView {
    pub(crate) fn parse(name: &str) -> Result<Self> {
        match name {
            "three_quarter" => Ok(Self::ThreeQuarter),
            "front" => Ok(Self::Front),
            "back" => Ok(Self::Back),
            "left" => Ok(Self::Left),
            "right" => Ok(Self::Right),
            "top" => Ok(Self::Top),
            "bottom" => Ok(Self::Bottom),
            "quad_sheet" => Ok(Self::QuadSheet),
            _ => Err(format!(
                "unknown render_preview view {name:?}; expected one of three_quarter, front, back, left, right, top, bottom, quad_sheet"
            )
            .into()),
        }
    }

    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::ThreeQuarter => "three_quarter",
            Self::Front => "front",
            Self::Back => "back",
            Self::Left => "left",
            Self::Right => "right",
            Self::Top => "top",
            Self::Bottom => "bottom",
            Self::QuadSheet => "quad_sheet",
        }
    }
}

pub(crate) struct RenderOutput {
    pub png_bytes: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub view: &'static str,
    pub triangle_count: usize,
    pub vertex_count: usize,
    pub bounds: Option<([f32; 3], [f32; 3])>,
}

#[derive(Clone, Copy)]
struct Basis {
    right: [f32; 3],
    up: [f32; 3],
    fwd: [f32; 3],
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn add(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn scale(v: [f32; 3], s: f32) -> [f32; 3] {
    [v[0] * s, v[1] * s, v[2] * s]
}

fn normalize(v: [f32; 3]) -> [f32; 3] {
    let len = dot(v, v).sqrt();
    if len > 1e-12 && len.is_finite() {
        [v[0] / len, v[1] / len, v[2] / len]
    } else {
        [0.0, 0.0, 1.0]
    }
}

fn view_basis(view: CameraView) -> Basis {
    let (eye_dir, world_up) = match view {
        CameraView::ThreeQuarter | CameraView::QuadSheet => ([1.0, -1.25, 0.95], [0.0, 0.0, 1.0]),
        CameraView::Front => ([0.0, -1.0, 0.0], [0.0, 0.0, 1.0]),
        CameraView::Back => ([0.0, 1.0, 0.0], [0.0, 0.0, 1.0]),
        CameraView::Left => ([-1.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
        CameraView::Right => ([1.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
        CameraView::Top => ([0.0, 0.0, 1.0], [0.0, 1.0, 0.0]),
        CameraView::Bottom => ([0.0, 0.0, -1.0], [0.0, -1.0, 0.0]),
    };
    let fwd = normalize(eye_dir);
    let right = normalize(cross(world_up, fwd));
    let up = normalize(cross(fwd, right));
    Basis { right, up, fwd }
}

fn material_color(material_id: u32, overrides: &BTreeMap<u32, ViewMaterial>) -> [f32; 3] {
    if let Some(mat) = overrides.get(&material_id)
        && let Some(color) = &mat.base_color
        && color.len() >= 3
    {
        return [color[0] as f32, color[1] as f32, color[2] as f32];
    }
    const PALETTE: &[[f32; 3]] = &[
        [0.62, 0.67, 0.74], // neutral studio steel-clay
        [0.78, 0.44, 0.34], // terracotta
        [0.36, 0.64, 0.56], // sage teal
        [0.78, 0.66, 0.34], // warm brass
        [0.44, 0.54, 0.78], // cobalt
        [0.66, 0.46, 0.68], // muted plum
        [0.52, 0.68, 0.42], // olive green
        [0.74, 0.54, 0.44], // copper
    ];
    PALETTE[(material_id as usize) % PALETTE.len()]
}

fn linear_to_srgb_u8(v: f32) -> u8 {
    let c = v.clamp(0.0, 1.0);
    let srgb = if c <= 0.0031308 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    };
    (srgb.clamp(0.0, 1.0) * 255.0).round() as u8
}

struct Framebuffer {
    width: usize,
    height: usize,
    rgba: Vec<u8>,
    depth: Vec<f32>,
}

impl Framebuffer {
    fn new(width: usize, height: usize) -> Self {
        let pixels = width * height;
        let mut rgba = vec![0u8; pixels * 4];
        for y in 0..height {
            let t = if height > 1 {
                y as f32 / (height - 1) as f32
            } else {
                0.0
            };
            let r = (28.0 + t * 14.0) as u8;
            let g = (33.0 + t * 16.0) as u8;
            let b = (42.0 + t * 18.0) as u8;
            let row = y * width * 4;
            for x in 0..width {
                let idx = row + x * 4;
                rgba[idx] = r;
                rgba[idx + 1] = g;
                rgba[idx + 2] = b;
                rgba[idx + 3] = 255;
            }
        }
        Self {
            width,
            height,
            rgba,
            depth: vec![f32::NEG_INFINITY; pixels],
        }
    }

    fn draw_divider_hline(&mut self, y: usize) {
        if y >= self.height {
            return;
        }
        let row = y * self.width * 4;
        for x in 0..self.width {
            let idx = row + x * 4;
            self.rgba[idx] = 74;
            self.rgba[idx + 1] = 84;
            self.rgba[idx + 2] = 102;
            self.rgba[idx + 3] = 255;
        }
    }

    fn draw_divider_vline(&mut self, x: usize) {
        if x >= self.width {
            return;
        }
        for y in 0..self.height {
            let idx = (y * self.width + x) * 4;
            self.rgba[idx] = 74;
            self.rgba[idx + 1] = 84;
            self.rgba[idx + 2] = 102;
            self.rgba[idx + 3] = 255;
        }
    }
}

struct Viewport {
    x0: usize,
    y0: usize,
    w: usize,
    h: usize,
}

struct Projection {
    basis: Basis,
    center: [f32; 3],
    u_mid: f32,
    v_mid: f32,
    inv_span: f32,
    depth_span: f32,
    vx0: f32,
    vy0: f32,
    vw: f32,
    vh: f32,
}

impl Projection {
    fn fit(positions: &[[f32; 3]], basis: Basis, vp: &Viewport) -> Self {
        let mut lo = [f32::INFINITY; 3];
        let mut hi = [f32::NEG_INFINITY; 3];
        for p in positions {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        let center = if positions.is_empty() {
            [0.0; 3]
        } else {
            [
                0.5 * (lo[0] + hi[0]),
                0.5 * (lo[1] + hi[1]),
                0.5 * (lo[2] + hi[2]),
            ]
        };

        let mut u_min = f32::INFINITY;
        let mut u_max = f32::NEG_INFINITY;
        let mut v_min = f32::INFINITY;
        let mut v_max = f32::NEG_INFINITY;
        let mut z_min = f32::INFINITY;
        let mut z_max = f32::NEG_INFINITY;
        for &p in positions {
            let d = sub(p, center);
            let u = dot(d, basis.right);
            let v = dot(d, basis.up);
            let z = dot(d, basis.fwd);
            u_min = u_min.min(u);
            u_max = u_max.max(u);
            v_min = v_min.min(v);
            v_max = v_max.max(v);
            z_min = z_min.min(z);
            z_max = z_max.max(z);
        }

        let (u_mid, v_mid, half_extent, depth_span) = if positions.is_empty() {
            (0.0, 0.0, 1.0, 1.0)
        } else {
            let half_u = 0.5 * (u_max - u_min);
            let half_v = 0.5 * (v_max - v_min);
            let half = half_u.max(half_v).max(1e-4) * 1.15;
            (
                0.5 * (u_min + u_max),
                0.5 * (v_min + v_max),
                half,
                (z_max - z_min).max(1e-4),
            )
        };

        Self {
            basis,
            center,
            u_mid,
            v_mid,
            inv_span: 0.5 / half_extent,
            depth_span,
            vx0: vp.x0 as f32,
            vy0: vp.y0 as f32,
            vw: vp.w as f32,
            vh: vp.h as f32,
        }
    }

    fn project(&self, p: [f32; 3]) -> [f32; 3] {
        let d = sub(p, self.center);
        let u = dot(d, self.basis.right);
        let v = dot(d, self.basis.up);
        let z = dot(d, self.basis.fwd);
        let sx = self.vx0 + ((u - self.u_mid) * self.inv_span + 0.5) * self.vw;
        let sy = self.vy0 + (0.5 - (v - self.v_mid) * self.inv_span) * self.vh;
        [sx, sy, z]
    }
}

fn edge_fn(a: [f32; 3], b: [f32; 3], px: f32, py: f32) -> f32 {
    (px - a[0]) * (b[1] - a[1]) - (py - a[1]) * (b[0] - a[0])
}

#[allow(clippy::too_many_arguments)]
fn rasterize_view(
    fb: &mut Framebuffer,
    mesh: &PolyMesh,
    triangulation: &mesh_model::Triangulation,
    corner_normals: &[[[f32; 3]; 3]],
    view: CameraView,
    vp: Viewport,
    wireframe: bool,
    materials: &BTreeMap<u32, ViewMaterial>,
) {
    if triangulation.mesh.positions.is_empty() || triangulation.mesh.triangles.is_empty() {
        return;
    }
    let basis = view_basis(view);
    let proj = Projection::fit(&triangulation.mesh.positions, basis, &vp);
    let projected: Vec<[f32; 3]> = triangulation
        .mesh
        .positions
        .iter()
        .map(|&p| proj.project(p))
        .collect();

    let key_dir = normalize(add(
        add(scale(basis.right, 0.45), scale(basis.up, 0.62)),
        scale(basis.fwd, 0.78),
    ));
    let fill_dir = normalize(add(
        add(scale(basis.right, -0.62), scale(basis.up, 0.20)),
        scale(basis.fwd, 0.50),
    ));
    let rim_dir = normalize(add(
        add(scale(basis.right, 0.12), scale(basis.up, 0.85)),
        scale(basis.fwd, -0.25),
    ));
    let half_vec = normalize(add(key_dir, basis.fwd));

    let vp_x_min = vp.x0 as i32;
    let vp_y_min = vp.y0 as i32;
    let vp_x_max = (vp.x0 + vp.w).saturating_sub(1) as i32;
    let vp_y_max = (vp.y0 + vp.h).saturating_sub(1) as i32;

    for (tri_idx, tri) in triangulation.mesh.triangles.iter().enumerate() {
        let p0 = projected[tri[0] as usize];
        let p1 = projected[tri[1] as usize];
        let p2 = projected[tri[2] as usize];

        let area = edge_fn(p0, p1, p2[0], p2[1]);
        if area.abs() < 1e-6 {
            continue;
        }
        let inv_area = 1.0 / area;

        let min_x = p0[0].min(p1[0]).min(p2[0]).floor() as i32;
        let max_x = p0[0].max(p1[0]).max(p2[0]).ceil() as i32;
        let min_y = p0[1].min(p1[1]).min(p2[1]).floor() as i32;
        let max_y = p0[1].max(p1[1]).max(p2[1]).ceil() as i32;

        let x0 = min_x.max(vp_x_min);
        let x1 = max_x.min(vp_x_max);
        let y0 = min_y.max(vp_y_min);
        let y1 = max_y.min(vp_y_max);
        if x0 > x1 || y0 > y1 {
            continue;
        }

        let face_id = triangulation.triangle_faces[tri_idx];
        let mat_id = mesh.faces.get(&face_id).map_or(0, |f| f.material);
        let base_color = material_color(mat_id, materials);
        let [n0, n1, n2] = corner_normals[tri_idx];

        for py_i in y0..=y1 {
            let py = py_i as f32 + 0.5;
            let row = py_i as usize * fb.width;
            for px_i in x0..=x1 {
                let px = px_i as f32 + 0.5;
                let w0 = edge_fn(p1, p2, px, py) * inv_area;
                let w1 = edge_fn(p2, p0, px, py) * inv_area;
                let w2 = 1.0 - w0 - w1;
                if w0 < -1e-5 || w1 < -1e-5 || w2 < -1e-5 {
                    continue;
                }
                let z = w0 * p0[2] + w1 * p1[2] + w2 * p2[2];
                let idx = row + px_i as usize;
                if z <= fb.depth[idx] {
                    continue;
                }
                fb.depth[idx] = z;

                let mut n = normalize([
                    w0 * n0[0] + w1 * n1[0] + w2 * n2[0],
                    w0 * n0[1] + w1 * n1[1] + w2 * n2[1],
                    w0 * n0[2] + w1 * n1[2] + w2 * n2[2],
                ]);
                let back_dim = if dot(n, basis.fwd) < 0.0 {
                    n = scale(n, -1.0);
                    0.72
                } else {
                    1.0
                };

                let diff_key = dot(n, key_dir).max(0.0);
                let diff_fill = dot(n, fill_dir).max(0.0);
                let diff_rim = dot(n, rim_dir).max(0.0);
                let spec = dot(n, half_vec).max(0.0).powf(28.0) * 0.18;
                let hemi = 0.18 + 0.10 * (0.5 * dot(n, basis.up) + 0.5);

                let r = (base_color[0] * (hemi + 0.72 * diff_key + 0.22 * diff_fill)
                    + 0.10 * diff_rim
                    + spec)
                    * back_dim;
                let g = (base_color[1] * (hemi + 0.72 * diff_key + 0.24 * diff_fill)
                    + 0.11 * diff_rim
                    + spec)
                    * back_dim;
                let b = (base_color[2] * (hemi + 0.70 * diff_key + 0.28 * diff_fill)
                    + 0.13 * diff_rim
                    + spec)
                    * back_dim;

                let p_idx = idx * 4;
                fb.rgba[p_idx] = linear_to_srgb_u8(r);
                fb.rgba[p_idx + 1] = linear_to_srgb_u8(g);
                fb.rgba[p_idx + 2] = linear_to_srgb_u8(b);
                fb.rgba[p_idx + 3] = 255;
            }
        }
    }

    if wireframe {
        let z_bias = proj.depth_span * 0.004;
        let mut draw_segment = |a: [f32; 3], b: [f32; 3]| {
            let pa = proj.project(a);
            let pb = proj.project(b);
            let dx = pb[0] - pa[0];
            let dy = pb[1] - pa[1];
            let steps = dx.abs().max(dy.abs()).ceil() as i32;
            if steps <= 0 {
                return;
            }
            let inv = 1.0 / steps as f32;
            for step in 0..=steps {
                let t = step as f32 * inv;
                let sx = (pa[0] + dx * t).floor() as i32;
                let sy = (pa[1] + dy * t).floor() as i32;
                if sx < vp_x_min || sx > vp_x_max || sy < vp_y_min || sy > vp_y_max {
                    continue;
                }
                let z = pa[2] + (pb[2] - pa[2]) * t + z_bias;
                let idx = sy as usize * fb.width + sx as usize;
                if z >= fb.depth[idx] {
                    let p_idx = idx * 4;
                    // Blend crisp dark wireframe line cleanly over the shaded pixel.
                    fb.rgba[p_idx] = ((u16::from(fb.rgba[p_idx]) * 35 + 18 * 65) / 100) as u8;
                    fb.rgba[p_idx + 1] =
                        ((u16::from(fb.rgba[p_idx + 1]) * 35 + 24 * 65) / 100) as u8;
                    fb.rgba[p_idx + 2] =
                        ((u16::from(fb.rgba[p_idx + 2]) * 35 + 32 * 65) / 100) as u8;
                    fb.rgba[p_idx + 3] = 255;
                }
            }
        };

        if !mesh.edges.is_empty() {
            for edge in mesh.edges.values() {
                if let (Some(&a), Some(&b)) = (
                    mesh.vertices.get(&edge.vertices[0]),
                    mesh.vertices.get(&edge.vertices[1]),
                ) {
                    draw_segment(a, b);
                }
            }
        } else {
            for face in mesh.faces.values() {
                if let Ok(rings) = face.rings() {
                    for ring in rings {
                        for i in 0..ring.len() {
                            let va = ring[i];
                            let vb = ring[(i + 1) % ring.len()];
                            if let (Some(&a), Some(&b)) =
                                (mesh.vertices.get(&va), mesh.vertices.get(&vb))
                            {
                                draw_segment(a, b);
                            }
                        }
                    }
                }
            }
        }
    }
}

pub(crate) fn render_png(
    mesh: &PolyMesh,
    view: CameraView,
    size: u32,
    wireframe: bool,
    materials: &BTreeMap<u32, ViewMaterial>,
) -> Result<RenderOutput> {
    if !(MIN_SIZE..=MAX_SIZE).contains(&size) {
        return Err(format!("render_preview size must be in {MIN_SIZE}..={MAX_SIZE}").into());
    }

    let (triangulation, corner_normals) =
        mesh_model::shading::triangulate_with_corner_normals(mesh)?;

    let bounds = if mesh.vertices.is_empty() {
        None
    } else {
        let mut lo = [f32::INFINITY; 3];
        let mut hi = [f32::NEG_INFINITY; 3];
        for p in mesh.vertices.values() {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        Some((lo, hi))
    };

    let width = size as usize;
    let height = size as usize;
    let mut fb = Framebuffer::new(width, height);

    if view == CameraView::QuadSheet {
        let half_w = width / 2;
        let half_h = height / 2;
        let quads = [
            (
                CameraView::ThreeQuarter,
                Viewport {
                    x0: 0,
                    y0: 0,
                    w: half_w,
                    h: half_h,
                },
            ),
            (
                CameraView::Front,
                Viewport {
                    x0: half_w,
                    y0: 0,
                    w: width - half_w,
                    h: half_h,
                },
            ),
            (
                CameraView::Right,
                Viewport {
                    x0: 0,
                    y0: half_h,
                    w: half_w,
                    h: height - half_h,
                },
            ),
            (
                CameraView::Top,
                Viewport {
                    x0: half_w,
                    y0: half_h,
                    w: width - half_w,
                    h: height - half_h,
                },
            ),
        ];
        for (sub_view, vp) in quads {
            rasterize_view(
                &mut fb,
                mesh,
                &triangulation,
                &corner_normals,
                sub_view,
                vp,
                wireframe,
                materials,
            );
        }
        fb.draw_divider_vline(half_w);
        fb.draw_divider_hline(half_h);
    } else {
        rasterize_view(
            &mut fb,
            mesh,
            &triangulation,
            &corner_normals,
            view,
            Viewport {
                x0: 0,
                y0: 0,
                w: width,
                h: height,
            },
            wireframe,
            materials,
        );
    }

    let mut png_bytes = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut png_bytes, size, size);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header()?;
        writer.write_image_data(&fb.rgba)?;
    }

    Ok(RenderOutput {
        png_bytes,
        width: size,
        height: size,
        view: view.as_str(),
        triangle_count: triangulation.mesh.triangles.len(),
        vertex_count: mesh.vertices.len(),
        bounds,
    })
}
