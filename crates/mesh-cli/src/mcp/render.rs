//! Pure-Rust safe orthographic z-buffer rasterizer producing annotated PNG previews for MCP.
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

    pub(crate) fn badge_label(self) -> &'static str {
        match self {
            Self::ThreeQuarter => "3/4",
            Self::Front => "FRONT",
            Self::Back => "BACK",
            Self::Left => "LEFT",
            Self::Right => "RIGHT",
            Self::Top => "TOP",
            Self::Bottom => "BOTTOM",
            Self::QuadSheet => "QUAD",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum ShadingMode {
    #[default]
    Clay,
    Normals,
    Material,
}

impl ShadingMode {
    pub(crate) fn parse(name: &str) -> Result<Self> {
        match name {
            "clay" => Ok(Self::Clay),
            "normals" => Ok(Self::Normals),
            "material" => Ok(Self::Material),
            _ => Err(format!(
                "unknown render_preview shading {name:?}; expected one of clay, normals, material"
            )
            .into()),
        }
    }

    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Clay => "clay",
            Self::Normals => "normals",
            Self::Material => "material",
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct RoleLabel {
    pub name: String,
    pub position: [f32; 3],
}

pub(crate) struct RenderOptions<'a> {
    pub view: CameraView,
    pub size: u32,
    pub wireframe: bool,
    pub annotate: bool,
    pub labels: bool,
    pub shading: ShadingMode,
    pub materials: &'a BTreeMap<u32, ViewMaterial>,
    pub role_labels: &'a [RoleLabel],
}

pub(crate) struct VariantTile<'a> {
    pub name: String,
    pub valid: bool,
    pub mesh: Option<&'a PolyMesh>,
    pub view: CameraView,
    pub wireframe: bool,
    pub shading: ShadingMode,
    pub stats_line: String,
    pub error_detail: Option<String>,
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

pub(crate) type RenderResult = RenderOutput;

/// Pure-Rust 5x7 bitmap pixel font for printable ASCII (0x20..=0x7E).
/// Each glyph is 7 rows; bits 4..=0 of each byte encode left-to-right pixels.
const FONT_5X7: [[u8; 7]; 95] = [
    [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00], // ' '
    [0x04, 0x04, 0x04, 0x04, 0x04, 0x00, 0x04], // '!'
    [0x0A, 0x0A, 0x00, 0x00, 0x00, 0x00, 0x00], // '"'
    [0x0A, 0x1F, 0x0A, 0x0A, 0x1F, 0x0A, 0x00], // '#'
    [0x04, 0x0F, 0x14, 0x0E, 0x05, 0x1E, 0x04], // '$'
    [0x19, 0x19, 0x02, 0x04, 0x08, 0x13, 0x13], // '%'
    [0x0C, 0x12, 0x14, 0x08, 0x15, 0x12, 0x0D], // '&'
    [0x04, 0x04, 0x00, 0x00, 0x00, 0x00, 0x00], // '\''
    [0x02, 0x04, 0x08, 0x08, 0x08, 0x04, 0x02], // '('
    [0x08, 0x04, 0x02, 0x02, 0x02, 0x04, 0x08], // ')'
    [0x00, 0x04, 0x15, 0x0E, 0x15, 0x04, 0x00], // '*'
    [0x00, 0x04, 0x04, 0x1F, 0x04, 0x04, 0x00], // '+'
    [0x00, 0x00, 0x00, 0x00, 0x00, 0x04, 0x08], // ','
    [0x00, 0x00, 0x00, 0x1F, 0x00, 0x00, 0x00], // '-'
    [0x00, 0x00, 0x00, 0x00, 0x00, 0x06, 0x06], // '.'
    [0x01, 0x01, 0x02, 0x04, 0x08, 0x10, 0x10], // '/'
    [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E], // '0'
    [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E], // '1'
    [0x0E, 0x11, 0x01, 0x02, 0x04, 0x08, 0x1F], // '2'
    [0x1F, 0x02, 0x04, 0x02, 0x01, 0x11, 0x0E], // '3'
    [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02], // '4'
    [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E], // '5'
    [0x06, 0x08, 0x10, 0x1E, 0x11, 0x11, 0x0E], // '6'
    [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08], // '7'
    [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E], // '8'
    [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x02, 0x0C], // '9'
    [0x00, 0x06, 0x06, 0x00, 0x06, 0x06, 0x00], // ':'
    [0x00, 0x06, 0x06, 0x00, 0x06, 0x04, 0x08], // ';'
    [0x02, 0x04, 0x08, 0x10, 0x08, 0x04, 0x02], // '<'
    [0x00, 0x00, 0x1F, 0x00, 0x1F, 0x00, 0x00], // '='
    [0x08, 0x04, 0x02, 0x01, 0x02, 0x04, 0x08], // '>'
    [0x0E, 0x11, 0x01, 0x02, 0x04, 0x00, 0x04], // '?'
    [0x0E, 0x11, 0x17, 0x15, 0x17, 0x10, 0x0E], // '@'
    [0x0E, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11], // 'A'
    [0x1E, 0x11, 0x11, 0x1E, 0x11, 0x11, 0x1E], // 'B'
    [0x0E, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0E], // 'C'
    [0x1C, 0x12, 0x11, 0x11, 0x11, 0x12, 0x1C], // 'D'
    [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x1F], // 'E'
    [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x10], // 'F'
    [0x0E, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0F], // 'G'
    [0x11, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11], // 'H'
    [0x0E, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E], // 'I'
    [0x07, 0x02, 0x02, 0x02, 0x02, 0x12, 0x0C], // 'J'
    [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11], // 'K'
    [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1F], // 'L'
    [0x11, 0x1B, 0x15, 0x15, 0x11, 0x11, 0x11], // 'M'
    [0x11, 0x19, 0x15, 0x13, 0x11, 0x11, 0x11], // 'N'
    [0x0E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E], // 'O'
    [0x1E, 0x11, 0x11, 0x1E, 0x10, 0x10, 0x10], // 'P'
    [0x0E, 0x11, 0x11, 0x11, 0x15, 0x12, 0x0D], // 'Q'
    [0x1E, 0x11, 0x11, 0x1E, 0x14, 0x12, 0x11], // 'R'
    [0x0F, 0x10, 0x10, 0x0E, 0x01, 0x01, 0x1E], // 'S'
    [0x1F, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04], // 'T'
    [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E], // 'U'
    [0x11, 0x11, 0x11, 0x11, 0x11, 0x0A, 0x04], // 'V'
    [0x11, 0x11, 0x11, 0x15, 0x15, 0x1B, 0x11], // 'W'
    [0x11, 0x11, 0x0A, 0x04, 0x0A, 0x11, 0x11], // 'X'
    [0x11, 0x11, 0x0A, 0x04, 0x04, 0x04, 0x04], // 'Y'
    [0x1F, 0x01, 0x02, 0x04, 0x08, 0x10, 0x1F], // 'Z'
    [0x0E, 0x08, 0x08, 0x08, 0x08, 0x08, 0x0E], // '['
    [0x10, 0x10, 0x08, 0x04, 0x02, 0x01, 0x01], // '\\'
    [0x0E, 0x02, 0x02, 0x02, 0x02, 0x02, 0x0E], // ']'
    [0x04, 0x0A, 0x11, 0x00, 0x00, 0x00, 0x00], // '^'
    [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x1F], // '_'
    [0x08, 0x04, 0x00, 0x00, 0x00, 0x00, 0x00], // '`'
    [0x00, 0x00, 0x0E, 0x01, 0x0F, 0x11, 0x0F], // 'a'
    [0x10, 0x10, 0x1E, 0x11, 0x11, 0x11, 0x1E], // 'b'
    [0x00, 0x00, 0x0E, 0x10, 0x10, 0x11, 0x0E], // 'c'
    [0x01, 0x01, 0x0F, 0x11, 0x11, 0x11, 0x0F], // 'd'
    [0x00, 0x00, 0x0E, 0x11, 0x1F, 0x10, 0x0E], // 'e'
    [0x06, 0x08, 0x1E, 0x08, 0x08, 0x08, 0x08], // 'f'
    [0x00, 0x0F, 0x11, 0x11, 0x0F, 0x01, 0x0E], // 'g'
    [0x10, 0x10, 0x1E, 0x11, 0x11, 0x11, 0x11], // 'h'
    [0x04, 0x00, 0x0C, 0x04, 0x04, 0x04, 0x0E], // 'i'
    [0x02, 0x00, 0x06, 0x02, 0x02, 0x12, 0x0C], // 'j'
    [0x10, 0x10, 0x12, 0x14, 0x18, 0x14, 0x12], // 'k'
    [0x0C, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E], // 'l'
    [0x00, 0x00, 0x1A, 0x15, 0x15, 0x15, 0x15], // 'm'
    [0x00, 0x00, 0x1E, 0x11, 0x11, 0x11, 0x11], // 'n'
    [0x00, 0x00, 0x0E, 0x11, 0x11, 0x11, 0x0E], // 'o'
    [0x00, 0x00, 0x1E, 0x11, 0x1E, 0x10, 0x10], // 'p'
    [0x00, 0x00, 0x0F, 0x11, 0x0F, 0x01, 0x01], // 'q'
    [0x00, 0x00, 0x16, 0x19, 0x10, 0x10, 0x10], // 'r'
    [0x00, 0x00, 0x0F, 0x10, 0x0E, 0x01, 0x1E], // 's'
    [0x08, 0x08, 0x1E, 0x08, 0x08, 0x09, 0x06], // 't'
    [0x00, 0x00, 0x11, 0x11, 0x11, 0x13, 0x0D], // 'u'
    [0x00, 0x00, 0x11, 0x11, 0x11, 0x0A, 0x04], // 'v'
    [0x00, 0x00, 0x11, 0x11, 0x15, 0x15, 0x0A], // 'w'
    [0x00, 0x00, 0x11, 0x0A, 0x04, 0x0A, 0x11], // 'x'
    [0x00, 0x00, 0x11, 0x11, 0x0F, 0x01, 0x0E], // 'y'
    [0x00, 0x00, 0x1F, 0x02, 0x04, 0x08, 0x1F], // 'z'
    [0x02, 0x04, 0x04, 0x08, 0x04, 0x04, 0x02], // '{'
    [0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04], // '|'
    [0x08, 0x04, 0x04, 0x02, 0x04, 0x04, 0x08], // '}'
    [0x00, 0x00, 0x08, 0x15, 0x02, 0x00, 0x00], // '~'
];

fn glyph_for(ch: char) -> &'static [u8; 7] {
    if ch == '×' {
        // Render Unicode multiplication sign using crisp 'x' glyph.
        return &FONT_5X7[(b'x' - 0x20) as usize];
    }
    let b = ch as u32;
    if (0x20..=0x7E).contains(&b) {
        &FONT_5X7[(b - 0x20) as usize]
    } else {
        &FONT_5X7[(b'?' - 0x20) as usize]
    }
}

fn measure_text(text: &str, scale: i32) -> (i32, i32) {
    let s = scale.max(1);
    let count = text.chars().count() as i32;
    if count == 0 {
        return (0, 7 * s);
    }
    (count * 6 * s - s, 7 * s)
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

fn scale_v3(v: [f32; 3], s: f32) -> [f32; 3] {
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

const CLAY_COLOR: [f32; 3] = [0.76, 0.71, 0.65];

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

pub(crate) fn mesh_bounds(mesh: &PolyMesh) -> Option<([f32; 3], [f32; 3])> {
    if mesh.vertices.is_empty() {
        return None;
    }
    let mut lo = [f32::INFINITY; 3];
    let mut hi = [f32::NEG_INFINITY; 3];
    for p in mesh.vertices.values() {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    Some((lo, hi))
}

fn format_dim_value(v: f32) -> String {
    let v = if v.abs() < 1e-5 { 0.0 } else { v };
    let raw = if v.abs() >= 100.0 {
        format!("{v:.1}")
    } else if v.abs() >= 10.0 {
        format!("{v:.2}")
    } else {
        format!("{v:.3}")
    };
    if raw.contains('.') {
        let trimmed = raw.trim_end_matches('0').trim_end_matches('.');
        trimmed.to_owned()
    } else {
        raw
    }
}

fn format_bounds_header(bounds: Option<([f32; 3], [f32; 3])>) -> Option<String> {
    let (lo, hi) = bounds?;
    let w = format_dim_value((hi[0] - lo[0]).max(0.0));
    let d = format_dim_value((hi[1] - lo[1]).max(0.0));
    let h = format_dim_value((hi[2] - lo[2]).max(0.0));
    Some(format!("{w}x{d}x{h}"))
}

fn truncate_ascii(text: &str, max_chars: usize) -> String {
    let count = text.chars().count();
    if count <= max_chars {
        return text.to_owned();
    }
    if max_chars <= 2 {
        return text.chars().take(max_chars).collect();
    }
    let mut out: String = text.chars().take(max_chars - 2).collect();
    out.push_str("..");
    out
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

    fn blend_pixel(&mut self, x: i32, y: i32, rgb: [u8; 3], alpha: u8) {
        if x < 0 || y < 0 || x >= self.width as i32 || y >= self.height as i32 || alpha == 0 {
            return;
        }
        let idx = (y as usize * self.width + x as usize) * 4;
        if alpha == 255 {
            self.rgba[idx] = rgb[0];
            self.rgba[idx + 1] = rgb[1];
            self.rgba[idx + 2] = rgb[2];
            self.rgba[idx + 3] = 255;
        } else {
            let a = u16::from(alpha);
            let inv = 255 - a;
            self.rgba[idx] =
                ((u16::from(rgb[0]) * a + u16::from(self.rgba[idx]) * inv) / 255) as u8;
            self.rgba[idx + 1] =
                ((u16::from(rgb[1]) * a + u16::from(self.rgba[idx + 1]) * inv) / 255) as u8;
            self.rgba[idx + 2] =
                ((u16::from(rgb[2]) * a + u16::from(self.rgba[idx + 2]) * inv) / 255) as u8;
            self.rgba[idx + 3] = 255;
        }
    }

    fn fill_rect_alpha(&mut self, x0: i32, y0: i32, w: i32, h: i32, rgb: [u8; 3], alpha: u8) {
        if w <= 0 || h <= 0 {
            return;
        }
        let xa = x0.max(0);
        let ya = y0.max(0);
        let xb = (x0 + w).min(self.width as i32);
        let yb = (y0 + h).min(self.height as i32);
        for y in ya..yb {
            for x in xa..xb {
                self.blend_pixel(x, y, rgb, alpha);
            }
        }
    }

    fn fill_pill(&mut self, x0: i32, y0: i32, w: i32, h: i32, rgb: [u8; 3], alpha: u8) {
        if w <= 0 || h <= 0 {
            return;
        }
        for dy in 0..h {
            let inset = if (dy == 0 || dy == h - 1) && w >= 6 && h >= 6 {
                1
            } else {
                0
            };
            let y = y0 + dy;
            for dx in inset..(w - inset) {
                self.blend_pixel(x0 + dx, y, rgb, alpha);
            }
        }
    }

    fn stroke_pill(&mut self, x0: i32, y0: i32, w: i32, h: i32, rgb: [u8; 3], alpha: u8) {
        if w < 3 || h < 3 {
            return;
        }
        for dx in 1..(w - 1) {
            self.blend_pixel(x0 + dx, y0, rgb, alpha);
            self.blend_pixel(x0 + dx, y0 + h - 1, rgb, alpha);
        }
        for dy in 1..(h - 1) {
            self.blend_pixel(x0, y0 + dy, rgb, alpha);
            self.blend_pixel(x0 + w - 1, y0 + dy, rgb, alpha);
        }
    }

    fn draw_circle(&mut self, cx: i32, cy: i32, radius: i32, rgb: [u8; 3], alpha: u8) {
        let r2 = radius * radius;
        for dy in -radius..=radius {
            for dx in -radius..=radius {
                if dx * dx + dy * dy <= r2 {
                    self.blend_pixel(cx + dx, cy + dy, rgb, alpha);
                }
            }
        }
    }

    fn draw_line_2d(
        &mut self,
        start: [f32; 2],
        end: [f32; 2],
        rgb: [u8; 3],
        alpha: u8,
        thick: bool,
    ) {
        let [x0, y0] = start;
        let [x1, y1] = end;
        let dx = x1 - x0;
        let dy = y1 - y0;
        let steps = dx.abs().max(dy.abs()).ceil() as i32;
        if steps <= 0 {
            self.blend_pixel(x0.round() as i32, y0.round() as i32, rgb, alpha);
            return;
        }
        let inv = 1.0 / steps as f32;
        for i in 0..=steps {
            let t = i as f32 * inv;
            let px = (x0 + dx * t).round() as i32;
            let py = (y0 + dy * t).round() as i32;
            self.blend_pixel(px, py, rgb, alpha);
            if thick {
                self.blend_pixel(px + 1, py, rgb, alpha);
                self.blend_pixel(px, py + 1, rgb, alpha);
            }
        }
    }

    fn draw_text(&mut self, x: i32, y: i32, text: &str, rgb: [u8; 3], scale: i32) {
        let s = scale.max(1);
        let mut cursor_x = x;
        for ch in text.chars() {
            let glyph = glyph_for(ch);
            for (row, &bits) in glyph.iter().enumerate() {
                for col in 0..5 {
                    if (bits & (1 << (4 - col))) != 0 {
                        for sy in 0..s {
                            for sx in 0..s {
                                self.blend_pixel(
                                    cursor_x + col * s + sx,
                                    y + row as i32 * s + sy,
                                    rgb,
                                    255,
                                );
                            }
                        }
                    }
                }
            }
            cursor_x += 6 * s;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_badge(
        &mut self,
        x: i32,
        y: i32,
        text: &str,
        text_rgb: [u8; 3],
        bg_rgb: [u8; 3],
        bg_alpha: u8,
        border_rgb: Option<[u8; 3]>,
        scale: i32,
    ) -> (i32, i32) {
        let s = scale.max(1);
        let pad_x = 4 * s;
        let pad_y = 2 * s + 1;
        let (tw, th) = measure_text(text, s);
        let bw = tw + pad_x * 2;
        let bh = th + pad_y * 2;
        self.fill_pill(x, y, bw, bh, bg_rgb, bg_alpha);
        if let Some(border) = border_rgb {
            self.stroke_pill(x, y, bw, bh, border, 210);
        }
        self.draw_text(x + pad_x, y + pad_y, text, text_rgb, s);
        (bw, bh)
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

#[derive(Clone, Copy)]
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
    fn fit(positions: &[[f32; 3]], basis: Basis, vp: &Viewport, margin_scale: f32) -> Self {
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
            let half = half_u.max(half_v).max(1e-4) * margin_scale;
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

fn draw_axis_triad(fb: &mut Framebuffer, basis: Basis, vp: Viewport) -> [i32; 4] {
    let min_dim = vp.w.min(vp.h) as i32;
    let arm = if min_dim >= 260 {
        18.0
    } else if min_dim >= 150 {
        14.0
    } else {
        10.0
    };
    let pad = (arm as i32) + 12;
    let cx = vp.x0 as i32 + pad;
    let cy = (vp.y0 + vp.h) as i32 - pad;

    // Subtle dark backing disc so RGB axes stay legible over light geometry.
    fb.draw_circle(cx, cy, arm as i32 + 7, [14, 18, 26], 175);

    let mut axes = [
        ([1.0, 0.0, 0.0], [244, 92, 88], "X"),
        ([0.0, 1.0, 0.0], [98, 214, 126], "Y"),
        ([0.0, 0.0, 1.0], [88, 174, 252], "Z"),
    ];
    axes.sort_by(|a, b| {
        dot(a.0, basis.fwd)
            .partial_cmp(&dot(b.0, basis.fwd))
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    for (axis, color, label) in axes {
        let dx = dot(axis, basis.right) * arm;
        let dy = -dot(axis, basis.up) * arm;
        let x1 = cx as f32 + dx;
        let y1 = cy as f32 + dy;
        let len = (dx * dx + dy * dy).sqrt();
        if len >= 2.0 {
            fb.draw_line_2d([cx as f32, cy as f32], [x1, y1], color, 255, min_dim >= 160);
            fb.draw_circle(x1.round() as i32, y1.round() as i32, 1, color, 255);
            let lx = (cx as f32 + dx * (1.0 + 5.5 / len) - 2.5).round() as i32;
            let ly = (cy as f32 + dy * (1.0 + 5.5 / len) - 3.5).round() as i32;
            fb.draw_text(lx, ly, label, color, 1);
        } else {
            // Axis points directly toward/away from camera.
            fb.draw_circle(cx, cy, 2, color, 255);
        }
    }
    fb.draw_circle(cx, cy, 1, [235, 240, 248], 255);

    let r = arm as i32 + 9;
    [cx - r, cy - r, r * 2, r * 2]
}

fn rects_overlap(a: [i32; 4], b: [i32; 4]) -> bool {
    a[0] < b[0] + b[2] && a[0] + a[2] > b[0] && a[1] < b[1] + b[3] && a[1] + a[3] > b[1]
}

fn draw_role_callouts(
    fb: &mut Framebuffer,
    proj: &Projection,
    vp: Viewport,
    role_labels: &[RoleLabel],
    occupied: &mut Vec<[i32; 4]>,
) {
    if role_labels.is_empty() || vp.w < 96 || vp.h < 96 {
        return;
    }
    let vx0 = vp.x0 as i32;
    let vy0 = vp.y0 as i32;
    let vx1 = (vp.x0 + vp.w) as i32;
    let vy1 = (vp.y0 + vp.h) as i32;

    let mut projected: Vec<(&str, [f32; 3])> = role_labels
        .iter()
        .map(|l| (l.name.as_str(), proj.project(l.position)))
        .filter(|(_, p)| {
            p[0] >= vx0 as f32 + 4.0
                && p[0] <= vx1 as f32 - 4.0
                && p[1] >= vy0 as f32 + 4.0
                && p[1] <= vy1 as f32 - 4.0
        })
        .collect();
    // Front-most roles get placement priority.
    projected.sort_by(|a, b| {
        b.1[2]
            .partial_cmp(&a.1[2])
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.0.cmp(b.0))
    });

    const OFFSETS: &[(i32, i32)] = &[
        (12, -16),
        (12, 6),
        (-12, -16),
        (-12, 6),
        (0, -24),
        (0, 16),
        (24, -28),
        (-24, -28),
        (24, 20),
        (-24, 20),
        (0, -40),
        (0, 32),
        (40, -10),
        (-40, -10),
    ];

    for (raw_name, p) in projected.into_iter().take(16) {
        let label = truncate_ascii(raw_name, 18);
        let (tw, th) = measure_text(&label, 1);
        let bw = tw + 8;
        let bh = th + 6;
        let px = p[0].round() as i32;
        let py = p[1].round() as i32;

        let mut placed: Option<(i32, i32)> = None;
        for &(ox, oy) in OFFSETS {
            let bx = if ox < 0 {
                px + ox - bw
            } else if ox == 0 {
                px - bw / 2
            } else {
                px + ox
            };
            let by = py + oy;
            let bx = bx.clamp(vx0 + 4, (vx1 - bw - 4).max(vx0 + 4));
            let by = by.clamp(vy0 + 4, (vy1 - bh - 4).max(vy0 + 4));
            let padded = [bx - 2, by - 2, bw + 4, bh + 4];
            if !occupied.iter().any(|&o| rects_overlap(padded, o)) {
                occupied.push(padded);
                placed = Some((bx, by));
                break;
            }
        }

        let Some((bx, by)) = placed else {
            continue;
        };

        let anchor_x = (bx + bw / 2).clamp(bx, bx + bw);
        let anchor_y = if by + bh < py {
            by + bh
        } else if by > py {
            by
        } else {
            by + bh / 2
        };
        fb.draw_line_2d(
            [px as f32, py as f32],
            [anchor_x as f32, anchor_y as f32],
            [255, 214, 102],
            220,
            false,
        );
        fb.draw_circle(px, py, 3, [18, 22, 30], 255);
        fb.draw_circle(px, py, 2, [255, 214, 102], 255);
        fb.draw_badge(
            bx,
            by,
            &label,
            [248, 250, 252],
            [16, 20, 28],
            215,
            Some([255, 214, 102]),
            1,
        );
    }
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
    shading: ShadingMode,
    materials: &BTreeMap<u32, ViewMaterial>,
    margin_scale: f32,
) -> Option<Projection> {
    if triangulation.mesh.positions.is_empty() || triangulation.mesh.triangles.is_empty() {
        return None;
    }
    let basis = view_basis(view);
    let proj = Projection::fit(&triangulation.mesh.positions, basis, &vp, margin_scale);
    let projected: Vec<[f32; 3]> = triangulation
        .mesh
        .positions
        .iter()
        .map(|&p| proj.project(p))
        .collect();

    let key_dir = normalize(add(
        add(scale_v3(basis.right, 0.45), scale_v3(basis.up, 0.62)),
        scale_v3(basis.fwd, 0.78),
    ));
    let fill_dir = normalize(add(
        add(scale_v3(basis.right, -0.62), scale_v3(basis.up, 0.20)),
        scale_v3(basis.fwd, 0.50),
    ));
    let rim_dir = normalize(add(
        add(scale_v3(basis.right, 0.12), scale_v3(basis.up, 0.85)),
        scale_v3(basis.fwd, -0.25),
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
        let base_color = match shading {
            ShadingMode::Clay => CLAY_COLOR,
            ShadingMode::Material => {
                let mat_id = mesh.faces.get(&face_id).map_or(0, |f| f.material);
                material_color(mat_id, materials)
            }
            ShadingMode::Normals => [0.5, 0.5, 0.5],
        };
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

                let p_idx = idx * 4;
                if shading == ShadingMode::Normals {
                    // Unlit world-space RGB normal map encoding: [-1,1] -> [0,255].
                    fb.rgba[p_idx] = ((n[0] * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0).round() as u8;
                    fb.rgba[p_idx + 1] = ((n[1] * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0).round() as u8;
                    fb.rgba[p_idx + 2] = ((n[2] * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0).round() as u8;
                    fb.rgba[p_idx + 3] = 255;
                    continue;
                }

                let back_dim = if dot(n, basis.fwd) < 0.0 {
                    n = scale_v3(n, -1.0);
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

    Some(proj)
}

fn encode_png(fb: &Framebuffer) -> Result<Vec<u8>> {
    let mut png_bytes = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut png_bytes, fb.width as u32, fb.height as u32);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header()?;
        writer.write_image_data(&fb.rgba)?;
    }
    Ok(png_bytes)
}

pub(crate) fn render_png(mesh: &PolyMesh, opts: &RenderOptions<'_>) -> Result<RenderOutput> {
    if !(MIN_SIZE..=MAX_SIZE).contains(&opts.size) {
        return Err(format!("render_preview size must be in {MIN_SIZE}..={MAX_SIZE}").into());
    }

    let (triangulation, corner_normals) =
        mesh_model::shading::triangulate_with_corner_normals(mesh)?;
    let bounds = mesh_bounds(mesh);
    let dim_header = format_bounds_header(bounds);

    let width = opts.size as usize;
    let height = opts.size as usize;
    let mut fb = Framebuffer::new(width, height);
    let margin_scale = if opts.annotate || opts.labels {
        1.28
    } else {
        1.15
    };

    if opts.view == CameraView::QuadSheet {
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
                true,
            ),
            (
                CameraView::Front,
                Viewport {
                    x0: half_w,
                    y0: 0,
                    w: width - half_w,
                    h: half_h,
                },
                false,
            ),
            (
                CameraView::Right,
                Viewport {
                    x0: 0,
                    y0: half_h,
                    w: half_w,
                    h: height - half_h,
                },
                false,
            ),
            (
                CameraView::Top,
                Viewport {
                    x0: half_w,
                    y0: half_h,
                    w: width - half_w,
                    h: height - half_h,
                },
                false,
            ),
        ];
        for (sub_view, vp, show_dims) in quads {
            let proj = rasterize_view(
                &mut fb,
                mesh,
                &triangulation,
                &corner_normals,
                sub_view,
                vp,
                opts.wireframe,
                opts.shading,
                opts.materials,
                margin_scale,
            );
            let mut occupied = Vec::new();
            if opts.annotate {
                let (bw, bh) = fb.draw_badge(
                    vp.x0 as i32 + 6,
                    vp.y0 as i32 + 6,
                    sub_view.badge_label(),
                    [245, 248, 252],
                    [15, 20, 28],
                    205,
                    Some([90, 106, 130]),
                    1,
                );
                occupied.push([vp.x0 as i32 + 4, vp.y0 as i32 + 4, bw + 4, bh + 4]);
                if show_dims && let Some(header) = &dim_header {
                    let (tw, _) = measure_text(header, 1);
                    let dw = tw + 8;
                    let dx = (vp.x0 + vp.w) as i32 - dw - 6;
                    if dx > vp.x0 as i32 + bw + 10 {
                        let (dbw, dbh) = fb.draw_badge(
                            dx,
                            vp.y0 as i32 + 6,
                            header,
                            [190, 224, 255],
                            [15, 20, 28],
                            205,
                            Some([78, 118, 160]),
                            1,
                        );
                        occupied.push([dx - 2, vp.y0 as i32 + 4, dbw + 4, dbh + 4]);
                    }
                }
                occupied.push(draw_axis_triad(&mut fb, view_basis(sub_view), vp));
            }
            if opts.labels
                && sub_view == CameraView::ThreeQuarter
                && let Some(ref p) = proj
            {
                draw_role_callouts(&mut fb, p, vp, opts.role_labels, &mut occupied);
            }
        }
        fb.draw_divider_vline(half_w);
        fb.draw_divider_hline(half_h);
    } else {
        let vp = Viewport {
            x0: 0,
            y0: 0,
            w: width,
            h: height,
        };
        let proj = rasterize_view(
            &mut fb,
            mesh,
            &triangulation,
            &corner_normals,
            opts.view,
            vp,
            opts.wireframe,
            opts.shading,
            opts.materials,
            margin_scale,
        );
        let mut occupied = Vec::new();
        if opts.annotate {
            let text_scale = if opts.size >= 384 { 2 } else { 1 };
            let (bw, bh) = fb.draw_badge(
                8,
                8,
                opts.view.badge_label(),
                [245, 248, 252],
                [15, 20, 28],
                210,
                Some([96, 114, 140]),
                text_scale,
            );
            occupied.push([6, 6, bw + 4, bh + 4]);
            if let Some(header) = &dim_header {
                let dim_scale = 1;
                let (tw, _) = measure_text(header, dim_scale);
                let dw = tw + 8;
                let dx = width as i32 - dw - 8;
                if dx > bw + 14 {
                    let (dbw, dbh) = fb.draw_badge(
                        dx,
                        8,
                        header,
                        [190, 224, 255],
                        [15, 20, 28],
                        210,
                        Some([78, 118, 160]),
                        dim_scale,
                    );
                    occupied.push([dx - 2, 6, dbw + 4, dbh + 4]);
                }
            }
            occupied.push(draw_axis_triad(&mut fb, view_basis(opts.view), vp));
        }
        if opts.labels
            && let Some(ref p) = proj
        {
            draw_role_callouts(&mut fb, p, vp, opts.role_labels, &mut occupied);
        }
    }

    let png_bytes = encode_png(&fb)?;
    Ok(RenderOutput {
        png_bytes,
        width: opts.size,
        height: opts.size,
        view: opts.view.as_str(),
        triangle_count: triangulation.mesh.triangles.len(),
        vertex_count: mesh.vertices.len(),
        bounds,
    })
}

fn wrap_lines(text: &str, max_chars: usize, max_lines: usize) -> Vec<String> {
    if max_chars == 0 || max_lines == 0 {
        return Vec::new();
    }
    let mut lines = Vec::new();
    let mut current = String::new();
    for word in text.split_whitespace() {
        let word_len = word.chars().count();
        if current.is_empty() {
            if word_len <= max_chars {
                current.push_str(word);
            } else {
                current.push_str(&truncate_ascii(word, max_chars));
            }
        } else if current.chars().count() + 1 + word_len <= max_chars {
            current.push(' ');
            current.push_str(word);
        } else {
            lines.push(std::mem::take(&mut current));
            if lines.len() >= max_lines {
                break;
            }
            if word_len <= max_chars {
                current.push_str(word);
            } else {
                current.push_str(&truncate_ascii(word, max_chars));
            }
        }
    }
    if !current.is_empty() && lines.len() < max_lines {
        lines.push(current);
    }
    lines
}

pub(crate) fn render_variant_grid_png(
    tiles: &[VariantTile<'_>],
    tile_size: u32,
) -> Result<RenderResult> {
    if tiles.is_empty() || tiles.len() > 8 {
        return Err("render_variant_grid_png expects 1..=8 tiles".into());
    }
    if !(MIN_SIZE..=MAX_SIZE).contains(&tile_size) {
        return Err(format!("tile_size must be in {MIN_SIZE}..={MAX_SIZE}").into());
    }

    let cols = if tiles.len() <= 4 { 2 } else { 3 };
    let rows = tiles.len().div_ceil(cols);
    let ts = tile_size as usize;
    let width = cols * ts;
    let height = rows * ts;
    let mut fb = Framebuffer::new(width, height);
    let empty_materials = BTreeMap::new();

    let mut total_tris = 0usize;
    let mut total_verts = 0usize;

    for (idx, tile) in tiles.iter().enumerate() {
        let col = idx % cols;
        let row = idx / cols;
        let vp = Viewport {
            x0: col * ts,
            y0: row * ts,
            w: ts,
            h: ts,
        };
        let x0 = vp.x0 as i32;
        let y0 = vp.y0 as i32;

        if tile.valid
            && let Some(mesh) = tile.mesh
        {
            let (triangulation, corner_normals) =
                mesh_model::shading::triangulate_with_corner_normals(mesh)?;
            total_tris += triangulation.mesh.triangles.len();
            total_verts += mesh.vertices.len();

            let render_view = if tile.view == CameraView::QuadSheet {
                CameraView::ThreeQuarter
            } else {
                tile.view
            };
            let _ = rasterize_view(
                &mut fb,
                mesh,
                &triangulation,
                &corner_normals,
                render_view,
                vp,
                tile.wireframe,
                tile.shading,
                &empty_materials,
                1.30,
            );

            // Subtle green status accent bar at top of valid tile.
            fb.fill_rect_alpha(x0, y0, ts as i32, 3, [64, 210, 126], 230);

            // Top-left variant name badge.
            let max_name_chars = ((ts as i32 - 58) / 6).clamp(6, 20) as usize;
            let short_name = truncate_ascii(&tile.name, max_name_chars);
            fb.draw_badge(
                x0 + 6,
                y0 + 7,
                &short_name,
                [245, 248, 252],
                [15, 20, 28],
                215,
                Some([92, 110, 134]),
                1,
            );

            // Top-right PASS badge.
            let (pw, _) = measure_text("PASS", 1);
            let pass_bw = pw + 8;
            fb.draw_badge(
                x0 + ts as i32 - pass_bw - 6,
                y0 + 7,
                "PASS",
                [150, 255, 185],
                [16, 62, 38],
                235,
                Some([64, 210, 126]),
                1,
            );

            // Bottom-left RGB axis triad.
            draw_axis_triad(&mut fb, view_basis(render_view), vp);

            // Bottom-right compact stats pill.
            if !tile.stats_line.is_empty() {
                let stats_text = truncate_ascii(&tile.stats_line, 24);
                let (sw, sh) = measure_text(&stats_text, 1);
                let sbw = sw + 8;
                let sbh = sh + 6;
                fb.draw_badge(
                    x0 + ts as i32 - sbw - 6,
                    y0 + ts as i32 - sbh - 6,
                    &stats_text,
                    [210, 224, 242],
                    [15, 20, 28],
                    210,
                    Some([74, 88, 110]),
                    1,
                );
            }
        } else {
            // Rejected / invalid variant tile: dark crimson card + clear reason.
            fb.fill_rect_alpha(x0, y0, ts as i32, ts as i32, [46, 20, 24], 255);
            fb.fill_rect_alpha(x0, y0, ts as i32, 3, [238, 86, 86], 245);

            let max_name_chars = ((ts as i32 - 58) / 6).clamp(6, 20) as usize;
            let short_name = truncate_ascii(&tile.name, max_name_chars);
            fb.draw_badge(
                x0 + 6,
                y0 + 7,
                &short_name,
                [252, 238, 238],
                [30, 14, 18],
                225,
                Some([150, 72, 78]),
                1,
            );

            let (fw, _) = measure_text("FAIL", 1);
            let fail_bw = fw + 8;
            fb.draw_badge(
                x0 + ts as i32 - fail_bw - 6,
                y0 + 7,
                "FAIL",
                [255, 175, 175],
                [96, 22, 26],
                240,
                Some([238, 86, 86]),
                1,
            );

            let err_msg = tile
                .error_detail
                .as_deref()
                .unwrap_or("variant rejected by kernel");
            let max_chars = ((ts as i32 - 20) / 6).clamp(10, 34) as usize;
            let lines = wrap_lines(err_msg, max_chars, 5);
            let total_h = (lines.len() as i32) * 11;
            let start_y = y0 + (ts as i32 - total_h) / 2;
            for (li, line) in lines.iter().enumerate() {
                let (lw, _) = measure_text(line, 1);
                let lx = x0 + (ts as i32 - lw) / 2;
                fb.draw_text(lx, start_y + li as i32 * 11, line, [255, 206, 206], 1);
            }

            if !tile.stats_line.is_empty() {
                let stats_text = truncate_ascii(&tile.stats_line, 24);
                let (sw, sh) = measure_text(&stats_text, 1);
                let sbw = sw + 8;
                let sbh = sh + 6;
                fb.draw_badge(
                    x0 + ts as i32 - sbw - 6,
                    y0 + ts as i32 - sbh - 6,
                    &stats_text,
                    [255, 180, 180],
                    [34, 14, 18],
                    215,
                    Some([140, 62, 68]),
                    1,
                );
            }
        }
    }

    for c in 1..cols {
        fb.draw_divider_vline(c * ts);
    }
    for r in 1..rows {
        fb.draw_divider_hline(r * ts);
    }

    let png_bytes = encode_png(&fb)?;
    Ok(RenderOutput {
        png_bytes,
        width: width as u32,
        height: height as u32,
        view: "variant_grid",
        triangle_count: total_tris,
        vertex_count: total_verts,
        bounds: None,
    })
}
