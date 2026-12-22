//! Pure-Rust safe orthographic & perspective z-buffer rasterizer producing CAD-grade PNG previews for MCP.
use crate::{
    CameraOverride, OverlayFlags, RenderError, RenderMaterial, RenderOverlayData, Result,
    overlays::draw_debug_overlays,
};
use mesh_model::PolyMesh;
use std::collections::{BTreeMap, BTreeSet};

pub const DEFAULT_SIZE: u32 = 512;
pub const MIN_SIZE: u32 = 64;
pub const MAX_SIZE: u32 = 2048;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CameraView {
    ThreeQuarter,
    Front,
    Back,
    Left,
    Right,
    Top,
    Bottom,
    QuadSheet,
    CharacterTurnaround,
    ExpressionSheet,
    PoseSheet,
}

impl CameraView {
    pub fn parse(name: &str) -> Result<Self> {
        match name {
            "three_quarter" => Ok(Self::ThreeQuarter),
            "front" => Ok(Self::Front),
            "back" => Ok(Self::Back),
            "left" => Ok(Self::Left),
            "right" => Ok(Self::Right),
            "top" => Ok(Self::Top),
            "bottom" => Ok(Self::Bottom),
            "quad_sheet" => Ok(Self::QuadSheet),
            "character_turnaround" => Ok(Self::CharacterTurnaround),
            "expression_sheet" => Ok(Self::ExpressionSheet),
            "pose_sheet" => Ok(Self::PoseSheet),
            _ => Err(format!(
                "unknown render_preview view {name:?}; expected one of three_quarter, front, back, left, right, top, bottom, quad_sheet, character_turnaround, expression_sheet, pose_sheet"
            )
            .into()),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::ThreeQuarter => "three_quarter",
            Self::Front => "front",
            Self::Back => "back",
            Self::Left => "left",
            Self::Right => "right",
            Self::Top => "top",
            Self::Bottom => "bottom",
            Self::QuadSheet => "quad_sheet",
            Self::CharacterTurnaround => "character_turnaround",
            Self::ExpressionSheet => "expression_sheet",
            Self::PoseSheet => "pose_sheet",
        }
    }

    pub fn badge_label(self) -> &'static str {
        match self {
            Self::ThreeQuarter => "3/4",
            Self::Front => "FRONT",
            Self::Back => "BACK",
            Self::Left => "LEFT",
            Self::Right => "RIGHT",
            Self::Top => "TOP",
            Self::Bottom => "BOTTOM",
            Self::QuadSheet => "QUAD",
            Self::CharacterTurnaround => "TURNAROUND",
            Self::ExpressionSheet => "EXPRESSIONS",
            Self::PoseSheet => "POSES",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShadingMode {
    #[default]
    Clay,
    Normals,
    Material,
    VertexColor,
}

impl ShadingMode {
    pub fn parse(name: &str) -> Result<Self> {
        match name {
            "clay" => Ok(Self::Clay),
            "normals" => Ok(Self::Normals),
            "material" => Ok(Self::Material),
            "vcolor" => Ok(Self::VertexColor),
            _ => Err(format!(
                "unknown render_preview shading {name:?}; expected one of clay, normals, material, vcolor"
            )
            .into()),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Clay => "clay",
            Self::Normals => "normals",
            Self::Material => "material",
            Self::VertexColor => "vcolor",
        }
    }
}

#[derive(Clone, Debug)]
pub struct RoleLabel {
    pub name: String,
    pub position: [f32; 3],
}

static EMPTY_MATERIALS: BTreeMap<u32, RenderMaterial> = BTreeMap::new();
static EMPTY_PBR_MATERIALS: BTreeMap<u32, mesh_model::game::export::Material> = BTreeMap::new();
static EMPTY_EMBEDDED_TEXTURES: BTreeMap<String, Vec<u8>> = BTreeMap::new();

pub struct RenderOptions<'a> {
    pub view: CameraView,
    pub size: u32,
    pub wireframe: bool,
    pub annotate: bool,
    pub labels: bool,
    pub shading: ShadingMode,
    pub materials: &'a BTreeMap<u32, RenderMaterial>,
    pub pbr_materials: &'a BTreeMap<u32, mesh_model::game::export::Material>,
    pub embedded_textures: &'a BTreeMap<String, Vec<u8>>,
    pub role_labels: &'a [RoleLabel],
    pub aa: bool,
    pub ao: bool,
    pub perspective: bool,
    pub section_plane: Option<([f64; 3], [f64; 3])>,
    pub camera: CameraOverride,
    pub overlays: OverlayFlags,
    pub overlay_data: RenderOverlayData<'a>,
}

impl Default for RenderOptions<'_> {
    fn default() -> Self {
        Self {
            view: CameraView::ThreeQuarter,
            size: DEFAULT_SIZE,
            wireframe: false,
            annotate: true,
            labels: false,
            shading: ShadingMode::Clay,
            materials: &EMPTY_MATERIALS,
            pbr_materials: &EMPTY_PBR_MATERIALS,
            embedded_textures: &EMPTY_EMBEDDED_TEXTURES,
            role_labels: &[],
            aa: true,
            ao: true,
            perspective: false,
            section_plane: None,
            camera: CameraOverride::default(),
            overlays: OverlayFlags::default(),
            overlay_data: RenderOverlayData::default(),
        }
    }
}

pub struct VariantTile<'a> {
    pub name: String,
    pub valid: bool,
    pub mesh: Option<&'a PolyMesh>,
    pub view: CameraView,
    pub wireframe: bool,
    pub shading: ShadingMode,
    pub stats_line: String,
    pub error_detail: Option<String>,
}

pub struct RenderOutput {
    pub png_bytes: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub view: &'static str,
    pub triangle_count: usize,
    pub vertex_count: usize,
    pub bounds: Option<([f32; 3], [f32; 3])>,
}

pub type RenderResult = RenderOutput;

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
pub(crate) struct Basis {
    right: [f32; 3],
    up: [f32; 3],
    fwd: [f32; 3],
}

pub(crate) fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub(crate) fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

pub(crate) fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub(crate) fn add(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

pub(crate) fn scale_v3(v: [f32; 3], s: f32) -> [f32; 3] {
    [v[0] * s, v[1] * s, v[2] * s]
}

#[inline]
pub(crate) fn normalize(v: [f32; 3]) -> [f32; 3] {
    let len = dot(v, v).sqrt();
    if len > 1e-12 && len.is_finite() {
        let inv = 1.0 / len;
        [v[0] * inv, v[1] * inv, v[2] * inv]
    } else {
        [0.0, 0.0, 1.0]
    }
}

fn basis_from_eye(eye_dir: [f32; 3], world_up: [f32; 3]) -> Basis {
    let fwd = normalize(eye_dir);
    let right = normalize(cross(world_up, fwd));
    let up = normalize(cross(fwd, right));
    Basis { right, up, fwd }
}

fn character_front_basis() -> Basis {
    basis_from_eye([0.0, 1.0, 0.0], [0.0, 0.0, 1.0])
}

fn character_back_basis() -> Basis {
    basis_from_eye([0.0, -1.0, 0.0], [0.0, 0.0, 1.0])
}

fn head_three_quarter_basis() -> Basis {
    basis_from_eye([0.78, 1.15, 0.32], [0.0, 0.0, 1.0])
}

fn view_basis(view: CameraView) -> Basis {
    let (eye_dir, world_up) = match view {
        CameraView::ThreeQuarter
        | CameraView::QuadSheet
        | CameraView::CharacterTurnaround
        | CameraView::PoseSheet => ([1.0, -1.25, 0.95], [0.0, 0.0, 1.0]),
        CameraView::ExpressionSheet => ([0.78, 1.15, 0.32], [0.0, 0.0, 1.0]),
        CameraView::Front => ([0.0, -1.0, 0.0], [0.0, 0.0, 1.0]),
        CameraView::Back => ([0.0, 1.0, 0.0], [0.0, 0.0, 1.0]),
        CameraView::Left => ([-1.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
        CameraView::Right => ([1.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
        CameraView::Top => ([0.0, 0.0, 1.0], [0.0, 1.0, 0.0]),
        CameraView::Bottom => ([0.0, 0.0, -1.0], [0.0, -1.0, 0.0]),
    };
    basis_from_eye(eye_dir, world_up)
}

const CLAY_COLOR: [f32; 3] = [0.76, 0.71, 0.65];
// Warm coral-terracotta linear base color that shades near sRGB [224, 108, 80] on cutaway interiors.
const CUTAWAY_INTERIOR_LINEAR: [f32; 3] = [0.74, 0.155, 0.082];
const CUTAWAY_EDGE_RGB: [u8; 3] = [255, 168, 112];
const PERSPECTIVE_FOV_Y_DEG: f32 = 35.0;

fn material_color(material_id: u32, overrides: &BTreeMap<u32, RenderMaterial>) -> [f32; 3] {
    if let Some(mat) = overrides.get(&material_id)
        && let Some(color) = mat.base_color
    {
        return color;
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

static SRGB_LUT: std::sync::OnceLock<[u8; 16385]> = std::sync::OnceLock::new();
static SRGB_TO_LINEAR_LUT: std::sync::OnceLock<[f32; 256]> = std::sync::OnceLock::new();

#[inline]
fn srgb_lut() -> &'static [u8; 16385] {
    SRGB_LUT.get_or_init(|| {
        let mut lut = [0u8; 16385];
        for (i, slot) in lut.iter_mut().enumerate() {
            let c = i as f32 * (1.0 / 16384.0);
            let srgb = if c <= 0.0031308 {
                c * 12.92
            } else {
                1.055 * c.powf(1.0 / 2.4) - 0.055
            };
            *slot = (srgb.clamp(0.0, 1.0) * 255.0).round() as u8;
        }
        lut
    })
}

#[inline]
fn srgb_to_linear_lut() -> &'static [f32; 256] {
    SRGB_TO_LINEAR_LUT.get_or_init(|| {
        let mut lut = [0.0f32; 256];
        for (i, slot) in lut.iter_mut().enumerate() {
            let s = i as f32 * (1.0 / 255.0);
            *slot = if s <= 0.04045 {
                s / 12.92
            } else {
                ((s + 0.055) / 1.055).powf(2.4)
            };
        }
        lut
    })
}

#[inline]
fn linear_to_srgb_u8_lut(v: f32, lut: &[u8; 16385]) -> u8 {
    let c = v.clamp(0.0, 1.0);
    if c <= 0.0031308 {
        (c * (12.92 * 255.0)).round() as u8
    } else {
        let idx = (c * 16384.0).round() as usize;
        lut[idx]
    }
}

#[inline]
fn linear_rgb_to_srgb_rgba(c: [f32; 3], lut: &[u8; 16385]) -> [u8; 4] {
    [
        linear_to_srgb_u8_lut(c[0], lut),
        linear_to_srgb_u8_lut(c[1], lut),
        linear_to_srgb_u8_lut(c[2], lut),
        255,
    ]
}

const MAX_TEXTURE_DIM: u32 = 4096;
const MAX_TEXTURE_PIXELS: u64 = 16 * 1024 * 1024;
const MAX_TEXTURE_DECODED_BYTES: usize = 64 * 1024 * 1024;
const FALLBACK_VERTEX_COLOR: [f32; 4] = [0.45, 0.45, 0.45, 1.0];

struct DecodedPng {
    width: u32,
    height: u32,
    rgba: Vec<u8>,
}

fn decode_embedded_png(bytes: &[u8]) -> Option<DecodedPng> {
    let mut decoder = png::Decoder::new_with_limits(
        std::io::Cursor::new(bytes),
        png::Limits {
            bytes: MAX_TEXTURE_DECODED_BYTES,
        },
    );
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().ok()?;
    let info = reader.info();
    let width = info.width;
    let height = info.height;
    let pixels_u64 = u64::from(width) * u64::from(height);
    if width == 0
        || height == 0
        || width > MAX_TEXTURE_DIM
        || height > MAX_TEXTURE_DIM
        || pixels_u64 > MAX_TEXTURE_PIXELS
    {
        return None;
    }
    let out_size = reader
        .output_buffer_size()
        .filter(|&n| n <= MAX_TEXTURE_DECODED_BYTES)?;
    let mut raw = vec![0u8; out_size];
    let frame = reader.next_frame(&mut raw).ok()?;
    if frame.bit_depth != png::BitDepth::Eight {
        return None;
    }
    let data = &raw[..frame.buffer_size()];
    let pixels = (width as usize).checked_mul(height as usize)?;
    let rgba = match frame.color_type {
        png::ColorType::Rgba => {
            if data.len() != pixels * 4 {
                return None;
            }
            data.to_vec()
        }
        png::ColorType::Rgb => {
            if data.len() != pixels * 3 {
                return None;
            }
            let mut out = Vec::with_capacity(pixels * 4);
            for chunk in data.as_chunks::<3>().0 {
                out.extend_from_slice(&[chunk[0], chunk[1], chunk[2], 255]);
            }
            out
        }
        png::ColorType::Grayscale => {
            if data.len() != pixels {
                return None;
            }
            let mut out = Vec::with_capacity(pixels * 4);
            for &g in data {
                out.extend_from_slice(&[g, g, g, 255]);
            }
            out
        }
        png::ColorType::GrayscaleAlpha => {
            if data.len() != pixels * 2 {
                return None;
            }
            let mut out = Vec::with_capacity(pixels * 4);
            for chunk in data.as_chunks::<2>().0 {
                out.extend_from_slice(&[chunk[0], chunk[0], chunk[0], chunk[1]]);
            }
            out
        }
        png::ColorType::Indexed => return None,
    };
    Some(DecodedPng {
        width,
        height,
        rgba,
    })
}

fn decode_referenced_textures(
    pbr_materials: &BTreeMap<u32, mesh_model::game::export::Material>,
    embedded_textures: &BTreeMap<String, Vec<u8>>,
) -> BTreeMap<String, DecodedPng> {
    if pbr_materials.is_empty() || embedded_textures.is_empty() {
        return BTreeMap::new();
    }
    let mut uris = BTreeSet::<&str>::new();
    for mat in pbr_materials.values() {
        for tex_ref in [
            &mat.base_color_texture,
            &mat.metallic_roughness_texture,
            &mat.normal_texture,
            &mat.occlusion_texture,
        ]
        .into_iter()
        .flatten()
        {
            uris.insert(tex_ref.uri.as_str());
        }
    }
    let mut decoded = BTreeMap::new();
    for uri in uris {
        if let Some(bytes) = embedded_textures.get(uri)
            && let Some(img) = decode_embedded_png(bytes)
        {
            decoded.insert(uri.to_owned(), img);
        }
    }
    decoded
}

struct PreparedPbrMaterial<'a> {
    base_color: [f32; 4],
    metallic: f32,
    roughness: f32,
    double_sided: bool,
    alpha_mask: bool,
    alpha_cutoff: f32,
    normal_scale: f32,
    occlusion_strength: f32,
    emissive_factor: [f32; 3],
    base_color_tex: Option<&'a DecodedPng>,
    mr_tex: Option<&'a DecodedPng>,
    normal_tex: Option<&'a DecodedPng>,
    occlusion_tex: Option<&'a DecodedPng>,
}

struct PreparedPbrTable<'a> {
    slot_to_idx: BTreeMap<u32, usize>,
    materials: Vec<PreparedPbrMaterial<'a>>,
}

impl<'a> PreparedPbrTable<'a> {
    fn empty() -> Self {
        Self {
            slot_to_idx: BTreeMap::new(),
            materials: Vec::new(),
        }
    }

    fn build(
        pbr_materials: &BTreeMap<u32, mesh_model::game::export::Material>,
        decoded_textures: &'a BTreeMap<String, DecodedPng>,
    ) -> Self {
        if pbr_materials.is_empty() {
            return Self::empty();
        }
        let mut slot_to_idx = BTreeMap::new();
        let mut materials = Vec::with_capacity(pbr_materials.len());
        for (&slot, mat) in pbr_materials {
            let lookup = |tex_ref: &Option<mesh_model::game::export::TextureReference>| {
                tex_ref.as_ref().and_then(|r| decoded_textures.get(&r.uri))
            };
            let idx = materials.len();
            slot_to_idx.insert(slot, idx);
            materials.push(PreparedPbrMaterial {
                base_color: mat.base_color,
                metallic: mat.metallic,
                roughness: mat.roughness,
                double_sided: mat.double_sided,
                alpha_mask: mat.alpha_mode == Some(mesh_model::game::export::AlphaMode::Mask),
                alpha_cutoff: mat.alpha_cutoff,
                normal_scale: mat.normal_scale.unwrap_or(1.0),
                occlusion_strength: mat.occlusion_strength.unwrap_or(1.0),
                emissive_factor: mat.emissive_factor,
                base_color_tex: lookup(&mat.base_color_texture),
                mr_tex: lookup(&mat.metallic_roughness_texture),
                normal_tex: lookup(&mat.normal_texture),
                occlusion_tex: lookup(&mat.occlusion_texture),
            });
        }
        Self {
            slot_to_idx,
            materials,
        }
    }

    #[inline]
    fn idx_for_slot(&self, slot: u32) -> Option<usize> {
        self.slot_to_idx.get(&slot).copied()
    }
}

#[inline]
fn sample_bilinear_impl<const SRGB: bool>(
    tex: &DecodedPng,
    u: f32,
    v: f32,
    srgb_to_lin: &[f32; 256],
) -> [f32; 4] {
    let w = tex.width as usize;
    let h = tex.height as usize;
    if w == 0 || h == 0 {
        return [1.0, 1.0, 1.0, 1.0];
    }
    let uu = if u.is_finite() {
        u.rem_euclid(1.0)
    } else {
        0.0
    };
    let vv = if v.is_finite() {
        v.rem_euclid(1.0)
    } else {
        0.0
    };
    let fx = uu * (w as f32) - 0.5;
    let fy = vv * (h as f32) - 0.5;
    let ix0 = fx.floor() as i32;
    let iy0 = fy.floor() as i32;
    let tx = fx - ix0 as f32;
    let ty = fy - iy0 as f32;
    let x0 = ix0.rem_euclid(w as i32) as usize;
    let y0 = iy0.rem_euclid(h as i32) as usize;
    let x1 = if x0 + 1 < w { x0 + 1 } else { 0 };
    let y1 = if y0 + 1 < h { y0 + 1 } else { 0 };

    let i00 = (y0 * w + x0) * 4;
    let i10 = (y0 * w + x1) * 4;
    let i01 = (y1 * w + x0) * 4;
    let i11 = (y1 * w + x1) * 4;

    let w00 = (1.0 - tx) * (1.0 - ty);
    let w10 = tx * (1.0 - ty);
    let w01 = (1.0 - tx) * ty;
    let w11 = tx * ty;
    let rgba = &tex.rgba;
    const INV255: f32 = 1.0 / 255.0;

    if SRGB {
        let r = w00 * srgb_to_lin[rgba[i00] as usize]
            + w10 * srgb_to_lin[rgba[i10] as usize]
            + w01 * srgb_to_lin[rgba[i01] as usize]
            + w11 * srgb_to_lin[rgba[i11] as usize];
        let g = w00 * srgb_to_lin[rgba[i00 + 1] as usize]
            + w10 * srgb_to_lin[rgba[i10 + 1] as usize]
            + w01 * srgb_to_lin[rgba[i01 + 1] as usize]
            + w11 * srgb_to_lin[rgba[i11 + 1] as usize];
        let b = w00 * srgb_to_lin[rgba[i00 + 2] as usize]
            + w10 * srgb_to_lin[rgba[i10 + 2] as usize]
            + w01 * srgb_to_lin[rgba[i01 + 2] as usize]
            + w11 * srgb_to_lin[rgba[i11 + 2] as usize];
        let a = (w00 * f32::from(rgba[i00 + 3])
            + w10 * f32::from(rgba[i10 + 3])
            + w01 * f32::from(rgba[i01 + 3])
            + w11 * f32::from(rgba[i11 + 3]))
            * INV255;
        [r, g, b, a]
    } else {
        let r = (w00 * f32::from(rgba[i00])
            + w10 * f32::from(rgba[i10])
            + w01 * f32::from(rgba[i01])
            + w11 * f32::from(rgba[i11]))
            * INV255;
        let g = (w00 * f32::from(rgba[i00 + 1])
            + w10 * f32::from(rgba[i10 + 1])
            + w01 * f32::from(rgba[i01 + 1])
            + w11 * f32::from(rgba[i11 + 1]))
            * INV255;
        let b = (w00 * f32::from(rgba[i00 + 2])
            + w10 * f32::from(rgba[i10 + 2])
            + w01 * f32::from(rgba[i01 + 2])
            + w11 * f32::from(rgba[i11 + 2]))
            * INV255;
        let a = (w00 * f32::from(rgba[i00 + 3])
            + w10 * f32::from(rgba[i10 + 3])
            + w01 * f32::from(rgba[i01 + 3])
            + w11 * f32::from(rgba[i11 + 3]))
            * INV255;
        [r, g, b, a]
    }
}

#[inline]
fn sample_bilinear(tex: &DecodedPng, u: f32, v: f32) -> [f32; 4] {
    sample_bilinear_impl::<false>(tex, u, v, srgb_to_linear_lut())
}

#[inline]
fn sample_bilinear_srgb(tex: &DecodedPng, u: f32, v: f32, srgb_to_lin: &[f32; 256]) -> [f32; 4] {
    sample_bilinear_impl::<true>(tex, u, v, srgb_to_lin)
}

fn compute_triangle_tbn(
    p0: [f32; 3],
    p1: [f32; 3],
    p2: [f32; 3],
    uv0: [f32; 2],
    uv1: [f32; 2],
    uv2: [f32; 2],
    n_ref: [f32; 3],
) -> ([f32; 3], [f32; 3]) {
    let e1 = sub(p1, p0);
    let e2 = sub(p2, p0);
    let du1 = uv1[0] - uv0[0];
    let dv1 = uv1[1] - uv0[1];
    let du2 = uv2[0] - uv0[0];
    let dv2 = uv2[1] - uv0[1];
    let n = normalize(n_ref);
    let det = du1 * dv2 - dv1 * du2;
    if det.abs() > 1e-12 && det.is_finite() {
        let inv_det = 1.0 / det;
        let dp_du = scale_v3(sub(scale_v3(e1, dv2), scale_v3(e2, dv1)), inv_det);
        let dp_dv = scale_v3(sub(scale_v3(e2, du1), scale_v3(e1, du2)), inv_det);
        let t_orth = sub(dp_du, scale_v3(n, dot(dp_du, n)));
        if dot(t_orth, t_orth) > 1e-12 {
            let t = normalize(t_orth);
            let b_raw = cross(n, t);
            let sign = if dot(b_raw, dp_dv) < 0.0 { -1.0 } else { 1.0 };
            let b = normalize(scale_v3(b_raw, sign));
            return (t, b);
        }
    }
    let axis = if n[0].abs() < 0.9 {
        [1.0, 0.0, 0.0]
    } else {
        [0.0, 1.0, 0.0]
    };
    let t = normalize(cross(axis, n));
    let b = normalize(cross(n, t));
    (t, b)
}

fn triangle_corner_colors(
    mesh: &PolyMesh,
    triangulation: &mesh_model::Triangulation,
    tri_idx: usize,
) -> Option<[[f32; 4]; 3]> {
    if mesh.game_attributes.colors.is_empty() {
        return None;
    }
    let face_id = triangulation.triangle_faces[tri_idx];
    let face_colors = mesh.game_attributes.colors.get(&face_id)?;
    let face = mesh.faces.get(&face_id)?;
    if face_colors.len() != face.vertices.len() {
        return None;
    }
    let tri = triangulation.mesh.triangles[tri_idx];
    let tri_uvs = triangulation.mesh.corner_uvs[tri_idx];
    let mut out = [[1.0f32; 4]; 3];
    for k in 0..3 {
        let vid = triangulation.vertex_ids[tri[k] as usize];
        let uv = tri_uvs[k];
        let corner_idx = face
            .vertices
            .iter()
            .enumerate()
            .find(|&(ci, &v)| v == vid && face.corner_uvs.get(ci) == Some(&uv))
            .map(|(ci, _)| ci)
            .or_else(|| face.vertices.iter().position(|&v| v == vid));
        out[k] = corner_idx
            .and_then(|ci| face_colors.get(ci).copied())
            .unwrap_or([1.0; 4]);
    }
    Some(out)
}

#[inline]
fn pow28(x: f32) -> f32 {
    let x2 = x * x;
    let x4 = x2 * x2;
    let x7 = x4 * x2 * x;
    let x14 = x7 * x7;
    x14 * x14
}

pub fn mesh_bounds(mesh: &PolyMesh) -> Option<([f32; 3], [f32; 3])> {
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

pub(crate) fn truncate_ascii(text: &str, max_chars: usize) -> String {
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

fn trim_trailing_sep(chars: &[char]) -> &[char] {
    let mut end = chars.len();
    while end > 2 && matches!(chars[end - 1], '.' | '_' | '-') {
        end -= 1;
    }
    &chars[..end]
}

fn shorten_single_role(text: &str, max_chars: usize) -> String {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= max_chars {
        return text.to_owned();
    }
    if max_chars <= 3 {
        return truncate_ascii(text, max_chars);
    }
    let budget = max_chars - 2; // room for ".."
    if let Some((head, tail)) = text.rsplit_once('.') {
        let head_chars: Vec<char> = head.chars().collect();
        let tail_chars: Vec<char> = tail.chars().collect();
        if !head_chars.is_empty() && !tail_chars.is_empty() && tail_chars.len() + 2 <= budget {
            let prefix_len = (budget - tail_chars.len()).min(head_chars.len());
            let prefix: String = trim_trailing_sep(&head_chars[..prefix_len])
                .iter()
                .collect();
            return format!("{prefix}..{tail}");
        }
    }
    // Middle-shorten single long tokens or long suffixes to preserve both prefix and suffix.
    let prefix_len = budget.div_ceil(2);
    let suffix_len = budget - prefix_len;
    let prefix: String = trim_trailing_sep(&chars[..prefix_len]).iter().collect();
    let suffix: String = chars[chars.len() - suffix_len..].iter().collect();
    format!("{prefix}..{suffix}")
}

fn longest_common_prefix_chars(slices: &[&[char]]) -> usize {
    let Some(first) = slices.first() else {
        return 0;
    };
    let mut lcp = first.len();
    for s in &slices[1..] {
        let mut i = 0;
        let limit = lcp.min(s.len());
        while i < limit && first[i] == s[i] {
            i += 1;
        }
        lcp = i;
    }
    lcp
}

fn shorten_from_divergence(chars: &[char], lcp: usize, max_chars: usize) -> String {
    if chars.len() <= max_chars {
        return chars.iter().collect();
    }
    if max_chars <= 3 {
        let text: String = chars.iter().collect();
        return truncate_ascii(&text, max_chars);
    }
    // Back up slightly to a nearby separator so tokens like `01.cap` stay intact.
    let mut start = lcp.min(chars.len());
    if start > 0 {
        let lookback = start.saturating_sub(3);
        for pos in (lookback..start).rev() {
            if matches!(chars[pos], '_' | '.' | '-') {
                start = pos + 1;
                break;
            }
        }
    }
    let rest = &chars[start..];
    if rest.len() + 2 <= max_chars {
        let rest_str: String = rest.iter().collect();
        let head_room = max_chars - 2 - rest.len();
        if head_room >= 2 && start > 0 {
            let head: String = trim_trailing_sep(&chars[..head_room.min(start)])
                .iter()
                .collect();
            return format!("{head}..{rest_str}");
        }
        return format!("..{rest_str}");
    }
    let inner_budget = max_chars - 2;
    if let Some(dot_pos) = rest.iter().rposition(|&c| c == '.') {
        let rhead = &rest[..dot_pos];
        let rtail = &rest[dot_pos + 1..];
        if !rhead.is_empty() && !rtail.is_empty() && rtail.len() + 4 <= inner_budget {
            let rhead_len = (inner_budget - 2 - rtail.len()).min(rhead.len());
            let rhead_str: String = trim_trailing_sep(&rhead[..rhead_len]).iter().collect();
            let rtail_str: String = rtail.iter().collect();
            return format!("..{rhead_str}..{rtail_str}");
        }
    }
    if inner_budget >= 4 {
        let chunk: String = trim_trailing_sep(&rest[..inner_budget - 2])
            .iter()
            .collect();
        format!("..{chunk}..")
    } else {
        let chunk: String = rest[..inner_budget.min(rest.len())].iter().collect();
        format!("..{chunk}")
    }
}

/// Shorten a batch of role names to `<= max_chars` while preserving distinguishing prefixes
/// (`prefix..suffix`) and guaranteeing unique display strings across the entire batch.
fn shorten_role_labels_unique<S: AsRef<str>>(names: &[S], max_chars: usize) -> Vec<String> {
    if names.is_empty() {
        return Vec::new();
    }
    if max_chars == 0 {
        return vec![String::new(); names.len()];
    }
    let mut out: Vec<String> = names
        .iter()
        .map(|n| shorten_single_role(n.as_ref(), max_chars))
        .collect();

    let mut groups: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (idx, label) in out.iter().enumerate() {
        groups.entry(label.clone()).or_default().push(idx);
    }

    let mut used: BTreeSet<String> = BTreeSet::new();
    for (label, idxs) in &groups {
        if idxs.len() == 1 {
            used.insert(label.clone());
        }
    }

    for idxs in groups.values() {
        if idxs.len() <= 1 {
            continue;
        }
        let orig_chars: Vec<Vec<char>> = idxs
            .iter()
            .map(|&idx| names[idx].as_ref().chars().collect())
            .collect();

        // Attempt 1: wider prefix slice (gives prefix up to max_chars - 2 chars).
        if max_chars >= 4 {
            let wider: Vec<String> = orig_chars
                .iter()
                .map(|chars| {
                    if chars.len() <= max_chars {
                        chars.iter().collect()
                    } else {
                        let prefix: String =
                            trim_trailing_sep(&chars[..max_chars - 2]).iter().collect();
                        format!("{prefix}..")
                    }
                })
                .collect();
            let mut trial = BTreeSet::new();
            if wider
                .iter()
                .all(|cand| !used.contains(cand) && trial.insert(cand.clone()))
            {
                for (&idx, cand) in idxs.iter().zip(wider) {
                    used.insert(cand.clone());
                    out[idx] = cand;
                }
                continue;
            }
        }

        // Attempt 2: slice starting at the point where the colliding names diverge.
        let char_refs: Vec<&[char]> = orig_chars.iter().map(Vec::as_slice).collect();
        let lcp = longest_common_prefix_chars(&char_refs);
        let diverged: Vec<String> = orig_chars
            .iter()
            .map(|chars| shorten_from_divergence(chars, lcp, max_chars))
            .collect();
        let mut trial = BTreeSet::new();
        if diverged
            .iter()
            .all(|cand| !used.contains(cand) && trial.insert(cand.clone()))
        {
            for (&idx, cand) in idxs.iter().zip(diverged) {
                used.insert(cand.clone());
                out[idx] = cand;
            }
            continue;
        }

        // Attempt 3: guaranteed fallback with `#2`, `#3`, ... numeric tag.
        for (pos, &idx) in idxs.iter().enumerate() {
            if pos == 0 && !used.contains(&out[idx]) {
                used.insert(out[idx].clone());
                continue;
            }
            let base_chars: Vec<char> = out[idx].chars().collect();
            let mut n = 2usize;
            loop {
                let tag = format!("#{n}");
                let tag_len = tag.chars().count();
                let candidate = if tag_len >= max_chars {
                    let digits = n.to_string();
                    digits.chars().take(max_chars).collect()
                } else {
                    let keep = max_chars - tag_len;
                    let prefix: String = base_chars.iter().take(keep).collect();
                    format!("{prefix}{tag}")
                };
                if !used.contains(&candidate) || n > 999 {
                    used.insert(candidate.clone());
                    out[idx] = candidate;
                    break;
                }
                n += 1;
            }
        }
    }

    out
}

pub(crate) struct Framebuffer {
    width: usize,
    height: usize,
    rgba: Vec<u8>,
    depth: Vec<f32>,
}

impl Framebuffer {
    fn new(width: usize, height: usize) -> Self {
        Self::new_tile_background(width, height, 0, height, 1)
    }

    /// Unfilled RGBA canvas with no depth buffer, for full-coverage blitted targets (e.g. QuadSheet).
    fn new_unfilled_canvas(width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            rgba: vec![0u8; width * height * 4],
            depth: Vec::new(),
        }
    }

    /// Create a framebuffer whose vertical studio backdrop matches rows `dest_y0..dest_y0+dest_h`
    /// of a canvas of height `full_height`, scaled by supersampling factor `ss` (`1` or `2`).
    fn new_tile_background(
        width: usize,
        height: usize,
        dest_y0: usize,
        full_height: usize,
        ss: usize,
    ) -> Self {
        let pixels = width * height;
        let mut rgba = vec![0u8; pixels * 4];
        let denom = full_height.saturating_sub(1).max(1) as f32;
        let inv_ss = 1.0 / ss.max(1) as f32;
        for y in 0..height {
            let canvas_y = dest_y0 as f32 + (y as f32 + 0.5) * inv_ss - 0.5;
            let t = (canvas_y / denom).clamp(0.0, 1.0);
            let r = (28.0 + t * 14.0) as u8;
            let g = (33.0 + t * 16.0) as u8;
            let b = (42.0 + t * 18.0) as u8;
            let row = y * width * 4;
            rgba[row..row + width * 4]
                .as_chunks_mut::<4>()
                .0
                .fill([r, g, b, 255]);
        }
        Self {
            width,
            height,
            rgba,
            depth: vec![f32::NEG_INFINITY; pixels],
        }
    }

    /// Downsample a 2x2 supersampled framebuffer to 1x, box-filtering RGB and averaging finite
    /// foreground depth per 2x2 block so SSAO can run at 1x resolution.
    fn downsample_2x2(&self) -> Self {
        let out_w = self.width / 2;
        let out_h = self.height / 2;
        let pixels = out_w * out_h;
        let mut rgba = vec![0u8; pixels * 4];
        let mut depth = vec![f32::NEG_INFINITY; pixels];
        let src_w = self.width;
        for dy in 0..out_h {
            let row0 = (dy * 2) * src_w;
            let row1 = row0 + src_w;
            let dst_row = dy * out_w;
            for dx in 0..out_w {
                let sx0 = dx * 2;
                let sx1 = sx0 + 1;
                let p00 = row0 + sx0;
                let p10 = row0 + sx1;
                let p01 = row1 + sx0;
                let p11 = row1 + sx1;
                let i00 = p00 * 4;
                let i10 = p10 * 4;
                let i01 = p01 * 4;
                let i11 = p11 * 4;
                let dst = (dst_row + dx) * 4;
                for c in 0..3 {
                    let sum = u16::from(self.rgba[i00 + c])
                        + u16::from(self.rgba[i10 + c])
                        + u16::from(self.rgba[i01 + c])
                        + u16::from(self.rgba[i11 + c]);
                    rgba[dst + c] = ((sum + 2) >> 2) as u8;
                }
                rgba[dst + 3] = 255;

                let d00 = self.depth[p00];
                let d10 = self.depth[p10];
                let d01 = self.depth[p01];
                let d11 = self.depth[p11];
                let mut z_sum = 0.0f32;
                let mut fg_cnt = 0u32;
                if d00.is_finite() {
                    z_sum += d00;
                    fg_cnt += 1;
                }
                if d10.is_finite() {
                    z_sum += d10;
                    fg_cnt += 1;
                }
                if d01.is_finite() {
                    z_sum += d01;
                    fg_cnt += 1;
                }
                if d11.is_finite() {
                    z_sum += d11;
                    fg_cnt += 1;
                }
                if fg_cnt == 4 {
                    depth[dst_row + dx] = z_sum * 0.25;
                } else if fg_cnt > 0 {
                    depth[dst_row + dx] = z_sum / (fg_cnt as f32);
                }
            }
        }
        Self {
            width: out_w,
            height: out_h,
            rgba,
            depth,
        }
    }

    /// Blit a rendered tile framebuffer into `self` at `vp`, applying a 2x2 box-filter downsample
    /// when `ss == 2`.
    fn blit_tile(&mut self, src: &Framebuffer, vp: Viewport, ss: usize) {
        let copy_depth = !self.depth.is_empty() && !src.depth.is_empty();
        if ss <= 1 {
            for dy in 0..vp.h {
                let dst_row = (vp.y0 + dy) * self.width + vp.x0;
                let src_row = dy * src.width;
                let dst_off = dst_row * 4;
                let src_off = src_row * 4;
                let row_bytes = vp.w * 4;
                self.rgba[dst_off..dst_off + row_bytes]
                    .copy_from_slice(&src.rgba[src_off..src_off + row_bytes]);
                if copy_depth {
                    self.depth[dst_row..dst_row + vp.w]
                        .copy_from_slice(&src.depth[src_row..src_row + vp.w]);
                }
            }
            return;
        }
        for dy in 0..vp.h {
            let sy0 = dy * 2;
            let sy1 = sy0 + 1;
            let row0 = sy0 * src.width;
            let row1 = sy1 * src.width;
            let dst_row = (vp.y0 + dy) * self.width + vp.x0;
            for dx in 0..vp.w {
                let sx0 = dx * 2;
                let sx1 = sx0 + 1;
                let i00 = (row0 + sx0) * 4;
                let i10 = (row0 + sx1) * 4;
                let i01 = (row1 + sx0) * 4;
                let i11 = (row1 + sx1) * 4;
                let dst = (dst_row + dx) * 4;
                for c in 0..3 {
                    let sum = u16::from(src.rgba[i00 + c])
                        + u16::from(src.rgba[i10 + c])
                        + u16::from(src.rgba[i01 + c])
                        + u16::from(src.rgba[i11 + c]);
                    self.rgba[dst + c] = ((sum + 2) >> 2) as u8;
                }
                self.rgba[dst + 3] = 255;
                if copy_depth {
                    let z = src.depth[row0 + sx0]
                        .max(src.depth[row0 + sx1])
                        .max(src.depth[row1 + sx0])
                        .max(src.depth[row1 + sx1]);
                    self.depth[dst_row + dx] = z;
                }
            }
        }
    }

    pub(crate) fn blend_pixel(&mut self, x: i32, y: i32, rgb: [u8; 3], alpha: u8) {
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
    pub(crate) fn draw_badge(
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
pub(crate) struct Viewport {
    pub(crate) x0: usize,
    pub(crate) y0: usize,
    pub(crate) w: usize,
    pub(crate) h: usize,
}

#[derive(Clone, Copy)]
enum ProjectionKind {
    Ortho {
        u_mid: f32,
        v_mid: f32,
        px_per_unit: f32,
    },
    Perspective {
        cam_dist: f32,
        near: f32,
        focal_px: f32,
    },
}

#[derive(Clone, Copy)]
pub(crate) struct Projection {
    basis: Basis,
    center: [f32; 3],
    depth_span: f32,
    vx0: f32,
    vy0: f32,
    vw: f32,
    vh: f32,
    kind: ProjectionKind,
}

impl Projection {
    fn fit(
        positions: &[[f32; 3]],
        basis: Basis,
        vp: &Viewport,
        margin_scale: f32,
        perspective: bool,
    ) -> Self {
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
        let mut radius = 0.0f32;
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
            radius = radius.max(dot(d, d).sqrt());
        }

        let vw = (vp.w as f32).max(1.0);
        let vh = (vp.h as f32).max(1.0);
        let depth_span = if positions.is_empty() {
            1.0
        } else {
            (z_max - z_min).max(1e-4)
        };

        let kind = if perspective {
            let radius = if positions.is_empty() {
                1.0
            } else {
                radius.max(1e-4)
            };
            let half_fov = 0.5 * PERSPECTIVE_FOV_Y_DEG.to_radians();
            let tan_half_y = half_fov.tan();
            let sin_half_y = half_fov.sin();
            let focal_px = 0.5 * vh / tan_half_y;
            let tan_half_x = (0.5 * vw) / focal_px;
            let sin_half_x = tan_half_x / (1.0 + tan_half_x * tan_half_x).sqrt();
            let eff_sin_half = sin_half_y.min(sin_half_x).max(1e-4);
            // Camera backed off by radius / sin(fov/2) * 1.15 (or margin_scale when padded for HUD/labels).
            let cam_dist = (radius / eff_sin_half) * margin_scale.max(1.15);
            let near = (cam_dist - radius * 1.5).max(cam_dist * 0.02).max(1e-4);
            ProjectionKind::Perspective {
                cam_dist,
                near,
                focal_px,
            }
        } else if positions.is_empty() {
            ProjectionKind::Ortho {
                u_mid: 0.0,
                v_mid: 0.0,
                px_per_unit: 0.5 * vw.min(vh),
            }
        } else {
            let half_u = (0.5 * (u_max - u_min)).max(1e-4) * margin_scale;
            let half_v = (0.5 * (v_max - v_min)).max(1e-4) * margin_scale;
            let px_per_unit = (0.5 * vw / half_u).min(0.5 * vh / half_v);
            ProjectionKind::Ortho {
                u_mid: 0.5 * (u_min + u_max),
                v_mid: 0.5 * (v_min + v_max),
                px_per_unit,
            }
        };

        Self {
            basis,
            center,
            depth_span,
            vx0: vp.x0 as f32,
            vy0: vp.y0 as f32,
            vw,
            vh,
            kind,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn fit_with_override(
        all_positions: &[[f32; 3]],
        fit_positions: &[[f32; 3]],
        basis: Basis,
        vp: &Viewport,
        margin_scale: f32,
        perspective: bool,
        target_override: Option<[f32; 3]>,
        explicit_dist: Option<f32>,
    ) -> Self {
        if target_override.is_none() && explicit_dist.is_none() {
            return Self::fit(fit_positions, basis, vp, margin_scale, perspective);
        }
        let ref_positions = if fit_positions.is_empty() {
            all_positions
        } else {
            fit_positions
        };
        let mut lo = [f32::INFINITY; 3];
        let mut hi = [f32::NEG_INFINITY; 3];
        for p in ref_positions {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        let fit_center = if ref_positions.is_empty() {
            [0.0; 3]
        } else {
            [
                0.5 * (lo[0] + hi[0]),
                0.5 * (lo[1] + hi[1]),
                0.5 * (lo[2] + hi[2]),
            ]
        };
        let center = target_override.unwrap_or(fit_center);

        let mut u_abs_max = 0.0f32;
        let mut v_abs_max = 0.0f32;
        let mut radius = 0.0f32;
        for &p in ref_positions {
            let d = sub(p, center);
            u_abs_max = u_abs_max.max(dot(d, basis.right).abs());
            v_abs_max = v_abs_max.max(dot(d, basis.up).abs());
            radius = radius.max(dot(d, d).sqrt());
        }
        let mut z_min = f32::INFINITY;
        let mut z_max = f32::NEG_INFINITY;
        let depth_pts = if all_positions.is_empty() {
            ref_positions
        } else {
            all_positions
        };
        for &p in depth_pts {
            let z = dot(sub(p, center), basis.fwd);
            z_min = z_min.min(z);
            z_max = z_max.max(z);
        }

        let vw = (vp.w as f32).max(1.0);
        let vh = (vp.h as f32).max(1.0);
        let depth_span = if depth_pts.is_empty() {
            explicit_dist.unwrap_or(1.0).max(1e-4)
        } else {
            (z_max - z_min).max(1e-4)
        };
        let half_fov = 0.5 * PERSPECTIVE_FOV_Y_DEG.to_radians();
        let tan_half_y = half_fov.tan();

        let kind = if perspective {
            let eff_radius = if ref_positions.is_empty() {
                1.0
            } else {
                radius.max(1e-4)
            };
            let sin_half_y = half_fov.sin();
            let focal_px = 0.5 * vh / tan_half_y;
            let tan_half_x = (0.5 * vw) / focal_px;
            let sin_half_x = tan_half_x / (1.0 + tan_half_x * tan_half_x).sqrt();
            let eff_sin_half = sin_half_y.min(sin_half_x).max(1e-4);
            let cam_dist = explicit_dist
                .unwrap_or_else(|| (eff_radius / eff_sin_half) * margin_scale.max(1.15));
            let near = if explicit_dist.is_some() {
                (cam_dist * 0.01).max(1e-4)
            } else {
                (cam_dist - eff_radius * 1.5).max(cam_dist * 0.02).max(1e-4)
            };
            ProjectionKind::Perspective {
                cam_dist,
                near,
                focal_px,
            }
        } else if let Some(dist) = explicit_dist {
            let half_h = (dist * tan_half_y).max(1e-4);
            let px_per_unit = (0.5 * vh) / half_h;
            ProjectionKind::Ortho {
                u_mid: 0.0,
                v_mid: 0.0,
                px_per_unit,
            }
        } else if ref_positions.is_empty() {
            ProjectionKind::Ortho {
                u_mid: 0.0,
                v_mid: 0.0,
                px_per_unit: 0.5 * vw.min(vh),
            }
        } else {
            let half_u = u_abs_max.max(1e-4) * margin_scale;
            let half_v = v_abs_max.max(1e-4) * margin_scale;
            let px_per_unit = (0.5 * vw / half_u).min(0.5 * vh / half_v);
            ProjectionKind::Ortho {
                u_mid: 0.0,
                v_mid: 0.0,
                px_per_unit,
            }
        };

        Self {
            basis,
            center,
            depth_span,
            vx0: vp.x0 as f32,
            vy0: vp.y0 as f32,
            vw,
            vh,
            kind,
        }
    }

    /// Derive a tile-local `ss`-scaled projection from a 1x projection in O(1).
    fn scaled_for_tile(&self, tile_vx0: usize, ss: usize) -> Self {
        let ss_f = ss as f32;
        let kind = match self.kind {
            ProjectionKind::Ortho {
                u_mid,
                v_mid,
                px_per_unit,
            } => ProjectionKind::Ortho {
                u_mid,
                v_mid,
                px_per_unit: px_per_unit * ss_f,
            },
            ProjectionKind::Perspective {
                cam_dist,
                near,
                focal_px,
            } => ProjectionKind::Perspective {
                cam_dist,
                near,
                focal_px: focal_px * ss_f,
            },
        };
        Self {
            basis: self.basis,
            center: self.center,
            depth_span: self.depth_span,
            vx0: tile_vx0 as f32,
            vy0: 0.0,
            vw: self.vw * ss_f,
            vh: self.vh * ss_f,
            kind,
        }
    }

    /// Project a 3D world point to `[sx, sy, z_fwd, inv_w]`.
    fn project_xyzw(&self, p: [f32; 3]) -> [f32; 4] {
        let d = sub(p, self.center);
        let u = dot(d, self.basis.right);
        let v = dot(d, self.basis.up);
        let z = dot(d, self.basis.fwd);
        match self.kind {
            ProjectionKind::Ortho {
                u_mid,
                v_mid,
                px_per_unit,
            } => {
                let sx = self.vx0 + 0.5 * self.vw + (u - u_mid) * px_per_unit;
                let sy = self.vy0 + 0.5 * self.vh - (v - v_mid) * px_per_unit;
                [sx, sy, z, 1.0]
            }
            ProjectionKind::Perspective {
                cam_dist,
                near,
                focal_px,
            } => {
                let cam_z = (cam_dist - z).max(near * 0.25);
                let inv_w = 1.0 / cam_z;
                let sx = self.vx0 + 0.5 * self.vw + u * (focal_px * inv_w);
                let sy = self.vy0 + 0.5 * self.vh - v * (focal_px * inv_w);
                [sx, sy, z, inv_w]
            }
        }
    }

    pub(crate) fn project(&self, p: [f32; 3]) -> [f32; 3] {
        let [sx, sy, z, _] = self.project_xyzw(p);
        [sx, sy, z]
    }

    #[inline]
    fn world_per_pixel(&self, z_fwd: f32) -> f32 {
        match self.kind {
            ProjectionKind::Ortho { px_per_unit, .. } => 1.0 / px_per_unit.max(1e-6),
            ProjectionKind::Perspective {
                cam_dist,
                near,
                focal_px,
            } => (cam_dist - z_fwd).max(near) / focal_px.max(1e-6),
        }
    }

    fn perspective_cam_dist(&self) -> Option<f32> {
        match self.kind {
            ProjectionKind::Ortho { .. } => None,
            ProjectionKind::Perspective { cam_dist, .. } => Some(cam_dist),
        }
    }

    fn eye_position(&self) -> Option<[f32; 3]> {
        match self.kind {
            ProjectionKind::Ortho { .. } => None,
            ProjectionKind::Perspective { cam_dist, .. } => {
                Some(add(self.center, scale_v3(self.basis.fwd, cam_dist)))
            }
        }
    }

    pub(crate) fn near_clip_plane(&self) -> Option<ClipPlane> {
        match self.kind {
            ProjectionKind::Ortho { .. } => None,
            ProjectionKind::Perspective { cam_dist, near, .. } => {
                let plane_pt = add(self.center, scale_v3(self.basis.fwd, cam_dist - near));
                Some(ClipPlane {
                    origin: [
                        f64::from(plane_pt[0]),
                        f64::from(plane_pt[1]),
                        f64::from(plane_pt[2]),
                    ],
                    normal: [
                        f64::from(self.basis.fwd[0]),
                        f64::from(self.basis.fwd[1]),
                        f64::from(self.basis.fwd[2]),
                    ],
                })
            }
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct ClipPlane {
    origin: [f64; 3],
    normal: [f64; 3],
}

impl ClipPlane {
    fn new(origin: [f64; 3], normal: [f64; 3]) -> Result<Self> {
        if !origin.iter().all(|v| v.is_finite()) || !normal.iter().all(|v| v.is_finite()) {
            return Err("section_plane origin and normal must be finite".into());
        }
        let len = (normal[0] * normal[0] + normal[1] * normal[1] + normal[2] * normal[2]).sqrt();
        if len <= 1e-12 {
            return Err("section_plane normal must be non-zero".into());
        }
        Ok(Self {
            origin,
            normal: [normal[0] / len, normal[1] / len, normal[2] / len],
        })
    }

    #[inline]
    pub(crate) fn signed_distance(&self, p: [f32; 3]) -> f64 {
        (f64::from(p[0]) - self.origin[0]) * self.normal[0]
            + (f64::from(p[1]) - self.origin[1]) * self.normal[1]
            + (f64::from(p[2]) - self.origin[2]) * self.normal[2]
    }
}

#[derive(Clone, Copy)]
struct ClipVertex {
    pos: [f32; 3],
    normal: [f32; 3],
    uv: [f32; 2],
    color: [f32; 4],
}

#[inline]
fn lerp_clip_vertex(a: ClipVertex, b: ClipVertex, t: f32) -> ClipVertex {
    let pos = [
        a.pos[0] + (b.pos[0] - a.pos[0]) * t,
        a.pos[1] + (b.pos[1] - a.pos[1]) * t,
        a.pos[2] + (b.pos[2] - a.pos[2]) * t,
    ];
    let normal = normalize([
        a.normal[0] + (b.normal[0] - a.normal[0]) * t,
        a.normal[1] + (b.normal[1] - a.normal[1]) * t,
        a.normal[2] + (b.normal[2] - a.normal[2]) * t,
    ]);
    let uv = [
        a.uv[0] + (b.uv[0] - a.uv[0]) * t,
        a.uv[1] + (b.uv[1] - a.uv[1]) * t,
    ];
    let color = [
        a.color[0] + (b.color[0] - a.color[0]) * t,
        a.color[1] + (b.color[1] - a.color[1]) * t,
        a.color[2] + (b.color[2] - a.color[2]) * t,
        a.color[3] + (b.color[3] - a.color[3]) * t,
    ];
    ClipVertex {
        pos,
        normal,
        uv,
        color,
    }
}

struct ClippedTriangles {
    tris: [[ClipVertex; 3]; 2],
    count: usize,
    cut_segment: Option<([f32; 3], [f32; 3])>,
}

/// Exact Sutherland-Hodgman 1-plane triangle clipping keeping `(p - origin)·normal <= 0`.
fn clip_triangle_plane(tri: [ClipVertex; 3], plane: &ClipPlane) -> ClippedTriangles {
    let d = [
        plane.signed_distance(tri[0].pos),
        plane.signed_distance(tri[1].pos),
        plane.signed_distance(tri[2].pos),
    ];
    let inside = [d[0] <= 0.0, d[1] <= 0.0, d[2] <= 0.0];
    if inside[0] && inside[1] && inside[2] {
        return ClippedTriangles {
            tris: [tri, tri],
            count: 1,
            cut_segment: None,
        };
    }
    if !inside[0] && !inside[1] && !inside[2] {
        return ClippedTriangles {
            tris: [tri, tri],
            count: 0,
            cut_segment: None,
        };
    }

    let mut poly = [tri[0]; 4];
    let mut poly_len = 0usize;
    let mut inters = [[0.0f32; 3]; 2];
    let mut inter_len = 0usize;

    for i in 0..3 {
        let j = (i + 1) % 3;
        let a = tri[i];
        let b = tri[j];
        let da = d[i];
        let db = d[j];
        let a_in = inside[i];
        let b_in = inside[j];

        if a_in && b_in {
            poly[poly_len] = b;
            poly_len += 1;
        } else if a_in && !b_in {
            let denom = da - db;
            let t = if denom.abs() > 1e-15 {
                (da / denom).clamp(0.0, 1.0) as f32
            } else {
                0.0
            };
            let v = lerp_clip_vertex(a, b, t);
            poly[poly_len] = v;
            poly_len += 1;
            if inter_len < 2 {
                inters[inter_len] = v.pos;
                inter_len += 1;
            }
        } else if !a_in && b_in {
            let denom = da - db;
            let t = if denom.abs() > 1e-15 {
                (da / denom).clamp(0.0, 1.0) as f32
            } else {
                0.0
            };
            let v = lerp_clip_vertex(a, b, t);
            poly[poly_len] = v;
            poly_len += 1;
            if inter_len < 2 {
                inters[inter_len] = v.pos;
                inter_len += 1;
            }
            poly[poly_len] = b;
            poly_len += 1;
        }
    }

    let cut_segment = if inter_len == 2 {
        let diff = sub(inters[1], inters[0]);
        if dot(diff, diff) > 1e-12 {
            Some((inters[0], inters[1]))
        } else {
            None
        }
    } else {
        None
    };

    match poly_len {
        3 => ClippedTriangles {
            tris: [[poly[0], poly[1], poly[2]], tri],
            count: 1,
            cut_segment,
        },
        4 => ClippedTriangles {
            tris: [[poly[0], poly[1], poly[2]], [poly[0], poly[2], poly[3]]],
            count: 2,
            cut_segment,
        },
        _ => ClippedTriangles {
            tris: [tri, tri],
            count: 0,
            cut_segment,
        },
    }
}

/// Clip a 3D line segment against the half-space `(p - origin)·normal <= 0`.
pub(crate) fn clip_segment_plane(
    a: [f32; 3],
    b: [f32; 3],
    plane: &ClipPlane,
) -> Option<([f32; 3], [f32; 3])> {
    let da = plane.signed_distance(a);
    let db = plane.signed_distance(b);
    if da > 0.0 && db > 0.0 {
        return None;
    }
    if da <= 0.0 && db <= 0.0 {
        return Some((a, b));
    }
    let denom = da - db;
    let t = if denom.abs() > 1e-15 {
        (da / denom).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };
    let m = [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ];
    if da > 0.0 { Some((m, b)) } else { Some((a, m)) }
}

/// Fast rational approximation of `atan(x)` with max error < 0.0045 rad (< 1 LSB in 8-bit AO).
#[inline(always)]
fn fast_atan(x: f32) -> f32 {
    let x2 = x * x;
    if x.abs() <= 1.0 {
        x / (1.0 + 0.28 * x2)
    } else {
        std::f32::consts::FRAC_PI_2.copysign(x) - x / (x2 + 0.28)
    }
}

/// Fast 8-direction opposing-pair depth-horizon SSAO / cavity darkening pass on foreground pixels.
/// Runs at 1x resolution over `fg_y_range` so background bands are skipped completely.
/// Multiplies pixel shading by `0.62..=1.0` so pockets, bores, steps, and creases pop without
/// falsely darkening tilted flat planes or silhouette edges.
fn apply_ssao(fb: &mut Framebuffer, proj: &Projection, fg_y_range: Option<(usize, usize)>) {
    const DIRS: [(i32, i32, f32); 8] = [
        (1, 0, 1.0),
        (1, 1, std::f32::consts::SQRT_2),
        (0, 1, 1.0),
        (-1, 1, std::f32::consts::SQRT_2),
        (-1, 0, 1.0),
        (-1, -1, std::f32::consts::SQRT_2),
        (0, -1, 1.0),
        (1, -1, std::f32::consts::SQRT_2),
    ];
    let Some((fg_y0, fg_y1)) = fg_y_range else {
        return;
    };
    let w = fb.width as i32;
    let h = fb.height as i32;
    if w < 8 || h < 8 {
        return;
    }
    let y_start = (fg_y0 as i32).clamp(0, h);
    let y_end = ((fg_y1 as i32) + 1).clamp(0, h);
    if y_start >= y_end {
        return;
    }

    let radii: [i32; 3] = if w.min(h) >= 160 {
        [1, 3, 7]
    } else {
        [1, 2, 4]
    };
    let max_r = radii[2];
    let max_radius_px = max_r as f32 * std::f32::consts::SQRT_2;
    let tan_0_08 = 0.08f32.tan();
    const INV_FRAC_PI_2: f32 = std::f32::consts::FRAC_2_PI;

    let mut offsets = [[(0i32, 0i32); 3]; 8];
    let mut flat_offsets = [[0isize; 3]; 8];
    let mut inv_dist_px = [[0.0f32; 3]; 8];
    let width_isize = fb.width as isize;
    for (d_idx, &(dx, dy, step_len)) in DIRS.iter().enumerate() {
        for (r_idx, &r) in radii.iter().enumerate() {
            let ox = dx * r;
            let oy = dy * r;
            offsets[d_idx][r_idx] = (ox, oy);
            flat_offsets[d_idx][r_idx] = oy as isize * width_isize + ox as isize;
            inv_dist_px[d_idx][r_idx] = 1.0 / ((r as f32) * step_len);
        }
    }

    let ortho_consts: Option<(f32, f32)> = match proj.kind {
        ProjectionKind::Ortho { px_per_unit, .. } => {
            let inv_world_per_px = px_per_unit.max(1e-6);
            let max_range = (1.0 / inv_world_per_px) * max_radius_px * 2.5;
            if max_range <= 1e-8 {
                return;
            }
            for row in &mut inv_dist_px {
                for v in row {
                    *v *= inv_world_per_px;
                }
            }
            Some((max_range, 1.0 / max_range))
        }
        ProjectionKind::Perspective { .. } => None,
    };

    #[allow(clippy::too_many_arguments)]
    #[inline(always)]
    fn shade_ssao_pixel<const CHECK_BOUNDS: bool, const IS_ORTHO: bool>(
        fb: &mut Framebuffer,
        proj: &Projection,
        x: i32,
        y: i32,
        idx: usize,
        w: i32,
        h: i32,
        max_radius_px: f32,
        tan_0_08: f32,
        offsets: &[[(i32, i32); 3]; 8],
        flat_offsets: &[[isize; 3]; 8],
        inv_dist_scale: &[[f32; 3]; 8],
        ortho_range: (f32, f32),
    ) {
        let z0 = fb.depth[idx];
        if !z0.is_finite() {
            return;
        }
        let (inv_world_per_px, max_range, inv_max_range) = if IS_ORTHO {
            (1.0, ortho_range.0, ortho_range.1)
        } else {
            let world_per_px = proj.world_per_pixel(z0);
            let max_range = world_per_px * max_radius_px * 2.5;
            if max_range <= 1e-8 {
                return;
            }
            (1.0 / world_per_px, max_range, 1.0 / max_range)
        };

        let mut max_slopes = [f32::NEG_INFINITY; 8];
        for d_idx in 0..8 {
            let mut best = f32::NEG_INFINITY;
            for r_idx in 0..3 {
                let zs = if CHECK_BOUNDS {
                    let (ox, oy) = offsets[d_idx][r_idx];
                    let sx = x + ox;
                    let sy = y + oy;
                    if sx < 0 || sx >= w || sy < 0 || sy >= h {
                        continue;
                    }
                    fb.depth[sy as usize * fb.width + sx as usize]
                } else {
                    let s_idx = (idx as isize + flat_offsets[d_idx][r_idx]) as usize;
                    fb.depth[s_idx]
                };
                if !zs.is_finite() {
                    continue;
                }
                let dz = zs - z0;
                if dz > max_range {
                    continue;
                }
                let mut slope = if IS_ORTHO {
                    dz * inv_dist_scale[d_idx][r_idx]
                } else {
                    dz * (inv_dist_scale[d_idx][r_idx] * inv_world_per_px)
                };
                if dz > 0.0 {
                    slope *= 1.0 - dz * inv_max_range;
                }
                if slope > best {
                    best = slope;
                }
            }
            max_slopes[d_idx] = best;
        }

        let mut occ_sum = 0.0f32;
        for pair in 0..4 {
            let sp = max_slopes[pair];
            let sn = max_slopes[pair + 4];
            if !sp.is_finite() || !sn.is_finite() {
                continue;
            }
            if sp <= 0.0 && sn <= 0.0 {
                continue;
            }
            let prod = sp * sn;
            let cavity = if prod < 1.0 {
                let denom = 1.0 - prod;
                let sum = sp + sn;
                if sum <= tan_0_08 * denom {
                    continue;
                }
                (fast_atan(sum / denom) - 0.08).max(0.0)
            } else {
                (fast_atan(sp) + fast_atan(sn) - 0.08).max(0.0)
            };
            occ_sum += (cavity * INV_FRAC_PI_2).min(1.0);
        }
        if occ_sum > 0.0 {
            let occ = (occ_sum * 0.25).clamp(0.0, 1.0);
            let ao_factor = (1.0 - 0.38 * occ).clamp(0.62, 1.0);
            let p_idx = idx * 4;
            fb.rgba[p_idx] = (f32::from(fb.rgba[p_idx]) * ao_factor).round() as u8;
            fb.rgba[p_idx + 1] = (f32::from(fb.rgba[p_idx + 1]) * ao_factor).round() as u8;
            fb.rgba[p_idx + 2] = (f32::from(fb.rgba[p_idx + 2]) * ao_factor).round() as u8;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn run_ssao_rows<const IS_ORTHO: bool>(
        fb: &mut Framebuffer,
        proj: &Projection,
        y_start: i32,
        y_end: i32,
        w: i32,
        h: i32,
        max_r: i32,
        max_radius_px: f32,
        tan_0_08: f32,
        offsets: &[[(i32, i32); 3]; 8],
        flat_offsets: &[[isize; 3]; 8],
        inv_dist_scale: &[[f32; 3]; 8],
        ortho_range: (f32, f32),
    ) {
        let fb_width = fb.width;
        if w > 2 * max_r && h > 2 * max_r {
            // Top border rows within foreground band
            for y in y_start..y_end.min(max_r) {
                let row = y as usize * fb_width;
                for x in 0..w {
                    shade_ssao_pixel::<true, IS_ORTHO>(
                        fb,
                        proj,
                        x,
                        y,
                        row + x as usize,
                        w,
                        h,
                        max_radius_px,
                        tan_0_08,
                        offsets,
                        flat_offsets,
                        inv_dist_scale,
                        ortho_range,
                    );
                }
            }
            // Middle rows: left border, fast bounds-free interior, right border
            let mid_start = y_start.max(max_r);
            let mid_end = y_end.min(h - max_r);
            for y in mid_start..mid_end {
                let row = y as usize * fb_width;
                for x in 0..max_r {
                    shade_ssao_pixel::<true, IS_ORTHO>(
                        fb,
                        proj,
                        x,
                        y,
                        row + x as usize,
                        w,
                        h,
                        max_radius_px,
                        tan_0_08,
                        offsets,
                        flat_offsets,
                        inv_dist_scale,
                        ortho_range,
                    );
                }
                for x in max_r..(w - max_r) {
                    shade_ssao_pixel::<false, IS_ORTHO>(
                        fb,
                        proj,
                        x,
                        y,
                        row + x as usize,
                        w,
                        h,
                        max_radius_px,
                        tan_0_08,
                        offsets,
                        flat_offsets,
                        inv_dist_scale,
                        ortho_range,
                    );
                }
                for x in (w - max_r)..w {
                    shade_ssao_pixel::<true, IS_ORTHO>(
                        fb,
                        proj,
                        x,
                        y,
                        row + x as usize,
                        w,
                        h,
                        max_radius_px,
                        tan_0_08,
                        offsets,
                        flat_offsets,
                        inv_dist_scale,
                        ortho_range,
                    );
                }
            }
            // Bottom border rows within foreground band
            for y in y_start.max(h - max_r)..y_end {
                let row = y as usize * fb_width;
                for x in 0..w {
                    shade_ssao_pixel::<true, IS_ORTHO>(
                        fb,
                        proj,
                        x,
                        y,
                        row + x as usize,
                        w,
                        h,
                        max_radius_px,
                        tan_0_08,
                        offsets,
                        flat_offsets,
                        inv_dist_scale,
                        ortho_range,
                    );
                }
            }
        } else {
            for y in y_start..y_end {
                let row = y as usize * fb_width;
                for x in 0..w {
                    shade_ssao_pixel::<true, IS_ORTHO>(
                        fb,
                        proj,
                        x,
                        y,
                        row + x as usize,
                        w,
                        h,
                        max_radius_px,
                        tan_0_08,
                        offsets,
                        flat_offsets,
                        inv_dist_scale,
                        ortho_range,
                    );
                }
            }
        }
    }

    if let Some(ortho_range) = ortho_consts {
        run_ssao_rows::<true>(
            fb,
            proj,
            y_start,
            y_end,
            w,
            h,
            max_r,
            max_radius_px,
            tan_0_08,
            &offsets,
            &flat_offsets,
            &inv_dist_px,
            ortho_range,
        );
    } else {
        run_ssao_rows::<false>(
            fb,
            proj,
            y_start,
            y_end,
            w,
            h,
            max_r,
            max_radius_px,
            tan_0_08,
            &offsets,
            &flat_offsets,
            &inv_dist_px,
            (0.0, 0.0),
        );
    }
}

fn edge_fn(a: [f32; 4], b: [f32; 4], px: f32, py: f32) -> f32 {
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

fn label_gutter_px(vp: Viewport, has_labels: bool) -> usize {
    if has_labels && vp.w >= 192 {
        (vp.w / 5).clamp(40, 106)
    } else {
        0
    }
}

struct MarginCalloutCandidate {
    label: String,
    px: i32,
    py: i32,
    z: f32,
    bw: i32,
    bh: i32,
}

struct PlacedCallout {
    label: String,
    px: i32,
    py: i32,
    bx: i32,
    by: i32,
    bw: i32,
    bh: i32,
    is_left: bool,
}

fn pack_margin_lane(
    mut candidates: Vec<MarginCalloutCandidate>,
    is_left: bool,
    vp: Viewport,
    occupied: &mut Vec<[i32; 4]>,
) -> Vec<PlacedCallout> {
    if candidates.is_empty() {
        return Vec::new();
    }
    let vx0 = vp.x0 as i32;
    let vy0 = vp.y0 as i32;
    let vx1 = (vp.x0 + vp.w) as i32;
    let vy1 = (vp.y0 + vp.h) as i32;
    let bh = candidates[0].bh;
    let gap = 4;
    let stride = bh + gap;
    let max_slots = (((vy1 - vy0 - 24).max(stride)) / stride).clamp(1, 10) as usize;

    // Prioritize front-most roles when there are more labels than vertical slots.
    if candidates.len() > max_slots {
        candidates.sort_by(|a, b| {
            b.z.partial_cmp(&a.z)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| a.label.cmp(&b.label))
        });
        candidates.truncate(max_slots);
    }

    // Sort top-to-bottom by projected screen Y so leader lines never cross.
    candidates.sort_by(|a, b| a.py.cmp(&b.py).then_with(|| a.label.cmp(&b.label)));

    let margin_pad = 6;
    let y_lo = vy0 + 6;
    let y_hi = vy1 - 6;

    let mut ys: Vec<i32> = candidates
        .iter()
        .map(|c| (c.py - c.bh / 2).clamp(y_lo, (y_hi - c.bh).max(y_lo)))
        .collect();

    let box_x_for = |bw: i32| -> i32 {
        if is_left {
            vx0 + margin_pad
        } else {
            (vx1 - bw - margin_pad).max(vx0 + margin_pad)
        }
    };

    // Push past occupied HUD rects (top badges, bottom-left axis triad) while sweeping top-to-bottom.
    for i in 0..candidates.len() {
        let bx = box_x_for(candidates[i].bw);
        let bw = candidates[i].bw;
        let ch = candidates[i].bh;
        let mut y = ys[i];
        if i > 0 {
            let prev_bottom = ys[i - 1] + candidates[i - 1].bh + gap;
            if y < prev_bottom {
                y = prev_bottom;
            }
        }
        // Iteratively push below any occupied rect in this lane.
        loop {
            let padded = [bx - 2, y - 2, bw + 4, ch + 4];
            let mut pushed = false;
            for &occ in occupied.iter() {
                if rects_overlap(padded, occ) {
                    y = occ[1] + occ[3] + 2;
                    pushed = true;
                }
            }
            if !pushed {
                break;
            }
        }
        ys[i] = y;
    }

    // Backward sweep if the stack overflowed the bottom edge of the tile.
    if let Some(&last_y) = ys.last() {
        let last_h = candidates[candidates.len() - 1].bh;
        if last_y + last_h > y_hi {
            let mut cursor_bottom = y_hi;
            for i in (0..candidates.len()).rev() {
                let bx = box_x_for(candidates[i].bw);
                let bw = candidates[i].bw;
                let ch = candidates[i].bh;
                let mut y = ys[i].min(cursor_bottom - ch);
                loop {
                    let padded = [bx - 2, y - 2, bw + 4, ch + 4];
                    let mut pushed = false;
                    for &occ in occupied.iter() {
                        if rects_overlap(padded, occ) {
                            y = occ[1] - ch - 2;
                            pushed = true;
                        }
                    }
                    if !pushed {
                        break;
                    }
                }
                ys[i] = y;
                cursor_bottom = y - gap;
            }
        }
    }

    let mut placed = Vec::with_capacity(candidates.len());
    for (c, by) in candidates.into_iter().zip(ys) {
        let bx = box_x_for(c.bw);
        if by < vy0 + 4 || by + c.bh > vy1 - 4 {
            continue;
        }
        let padded = [bx - 2, by - 2, c.bw + 4, c.bh + 4];
        if occupied.iter().any(|&o| rects_overlap(padded, o)) {
            continue;
        }
        occupied.push(padded);
        placed.push(PlacedCallout {
            label: c.label,
            px: c.px,
            py: c.py,
            bx,
            by,
            bw: c.bw,
            bh: c.bh,
            is_left,
        });
    }
    placed
}

const CALLOUT_DEDUP_RADIUS_PX: f32 = 6.0;

struct ProjectedCallout<'a> {
    orig_idx: usize,
    name: &'a str,
    sx: f32,
    sy: f32,
    z: f32,
}

fn extract_step_number(name: &str) -> u64 {
    let prefix = name.rsplit_once('.').map_or(name, |(head, _)| head);
    let bytes = prefix.as_bytes();
    let mut end = bytes.len();
    while end > 0 && !bytes[end - 1].is_ascii_digit() {
        end -= 1;
    }
    if end == 0 {
        return 0;
    }
    let mut start = end;
    while start > 0 && bytes[start - 1].is_ascii_digit() {
        start -= 1;
    }
    prefix[start..end].parse::<u64>().unwrap_or(0)
}

fn role_priority_key(name: &str, orig_idx: usize) -> (u8, u64, usize, usize, &str) {
    if !name.contains('.') {
        // User-named selections (e.g. "top"): prefer shortest name, then latest index.
        return (
            0,
            name.chars().count() as u64,
            usize::MAX - orig_idx,
            0,
            name,
        );
    }
    let prefix = name.rsplit_once('.').map_or(name, |(head, _)| head);
    let is_generic =
        prefix.starts_with("step_") || prefix.starts_with("op_") || prefix.starts_with("cmd_");
    let tier = if is_generic { 2 } else { 1 };
    let step_num = extract_step_number(name);
    (
        tier,
        u64::MAX - step_num,
        usize::MAX - orig_idx,
        name.chars().count(),
        name,
    )
}

fn candidate_is_better(a: &ProjectedCallout<'_>, b: &ProjectedCallout<'_>, depth_tol: f32) -> bool {
    if (a.z - b.z).abs() > depth_tol {
        return a.z > b.z;
    }
    role_priority_key(a.name, a.orig_idx) < role_priority_key(b.name, b.orig_idx)
}

fn deduplicate_projected_callouts<'a>(
    mut projected: Vec<ProjectedCallout<'a>>,
    depth_tol: f32,
) -> Vec<ProjectedCallout<'a>> {
    let radius_sq = CALLOUT_DEDUP_RADIUS_PX * CALLOUT_DEDUP_RADIUS_PX;
    projected.sort_by(|a, b| {
        role_priority_key(a.name, a.orig_idx).cmp(&role_priority_key(b.name, b.orig_idx))
    });
    let mut kept: Vec<ProjectedCallout<'a>> = Vec::with_capacity(projected.len());
    for cand in projected {
        let mut conflicts = Vec::new();
        for (idx, existing) in kept.iter().enumerate() {
            let dx = cand.sx - existing.sx;
            let dy = cand.sy - existing.sy;
            if dx * dx + dy * dy <= radius_sq {
                conflicts.push(idx);
            }
        }
        if conflicts.is_empty() {
            kept.push(cand);
        } else if conflicts
            .iter()
            .all(|&idx| candidate_is_better(&cand, &kept[idx], depth_tol))
        {
            for &idx in conflicts.iter().rev() {
                kept.remove(idx);
            }
            kept.push(cand);
        }
    }
    kept
}

fn draw_role_callouts(
    fb: &mut Framebuffer,
    proj: &Projection,
    vp: Viewport,
    role_labels: &[RoleLabel],
    occupied: &mut Vec<[i32; 4]>,
) -> Vec<[i32; 4]> {
    if role_labels.is_empty() || vp.w < 96 || vp.h < 96 {
        return Vec::new();
    }
    let vx0 = vp.x0 as i32;
    let vy0 = vp.y0 as i32;
    let vx1 = (vp.x0 + vp.w) as i32;
    let vy1 = (vp.y0 + vp.h) as i32;
    let mid_x = vp.x0 as f32 + vp.w as f32 * 0.5;
    let max_chars = if vp.w >= 384 {
        16
    } else if vp.w >= 240 {
        12
    } else {
        9
    };

    let mut projected = Vec::with_capacity(role_labels.len());
    for (orig_idx, l) in role_labels.iter().enumerate() {
        let p = proj.project(l.position);
        if p[0] < vx0 as f32 + 4.0
            || p[0] > vx1 as f32 - 4.0
            || p[1] < vy0 as f32 + 4.0
            || p[1] > vy1 as f32 - 4.0
        {
            continue;
        }
        projected.push(ProjectedCallout {
            orig_idx,
            name: &l.name,
            sx: p[0],
            sy: p[1],
            z: p[2],
        });
    }

    let depth_tol = (proj.depth_span * 1e-3).max(1e-4);
    let deduped = deduplicate_projected_callouts(projected, depth_tol);
    let raw_names: Vec<&str> = deduped.iter().map(|c| c.name).collect();
    let short_labels = shorten_role_labels_unique(&raw_names, max_chars);

    let mut left_bucket = Vec::new();
    let mut right_bucket = Vec::new();
    for (c, label) in deduped.into_iter().zip(short_labels) {
        let (tw, th) = measure_text(&label, 1);
        let candidate = MarginCalloutCandidate {
            label,
            px: c.sx.round() as i32,
            py: c.sy.round() as i32,
            z: c.z,
            bw: tw + 8,
            bh: th + 6,
        };
        if c.sx < mid_x {
            left_bucket.push(candidate);
        } else {
            right_bucket.push(candidate);
        }
    }

    let mut all_placed = pack_margin_lane(left_bucket, true, vp, occupied);
    all_placed.extend(pack_margin_lane(right_bucket, false, vp, occupied));

    let mut rects = Vec::with_capacity(all_placed.len());
    for item in all_placed {
        let pill_mid_y = (item.by + item.bh / 2) as f32;
        let (pill_edge_x, elbow_x) = if item.is_left {
            let edge = (item.bx + item.bw) as f32;
            let elbow = (edge + 10.0).min(item.px as f32).max(edge);
            (edge, elbow)
        } else {
            let edge = item.bx as f32;
            let elbow = (edge - 10.0).max(item.px as f32).min(edge);
            (edge, elbow)
        };

        // Crisp golden elbow leader: anchor dot -> elbow -> pill edge.
        fb.draw_line_2d(
            [item.px as f32, item.py as f32],
            [elbow_x, pill_mid_y],
            [255, 214, 102],
            225,
            false,
        );
        fb.draw_line_2d(
            [elbow_x, pill_mid_y],
            [pill_edge_x, pill_mid_y],
            [255, 214, 102],
            235,
            false,
        );
        fb.draw_circle(item.px, item.py, 3, [18, 22, 30], 255);
        fb.draw_circle(item.px, item.py, 2, [255, 214, 102], 255);
        fb.draw_badge(
            item.bx,
            item.by,
            &item.label,
            [248, 250, 252],
            [16, 20, 28],
            225,
            Some([255, 214, 102]),
            1,
        );
        rects.push([item.bx, item.by, item.bw, item.bh]);
    }
    rects
}

#[allow(clippy::too_many_arguments)]
#[inline]
fn shade_surface_rgba(
    mut n: [f32; 3],
    view_dir: [f32; 3],
    base_color: [f32; 3],
    shading: ShadingMode,
    has_section: bool,
    key_dir: [f32; 3],
    fill_dir: [f32; 3],
    rim_dir: [f32; 3],
    half_vec: [f32; 3],
    basis_up: [f32; 3],
    lut: &[u8; 16385],
) -> [u8; 4] {
    if shading == ShadingMode::Normals {
        return [
            ((n[0] * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0).round() as u8,
            ((n[1] * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0).round() as u8,
            ((n[2] * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0).round() as u8,
            255,
        ];
    }

    let is_back = dot(n, view_dir) < 0.0;
    let (surf_color, back_dim, spec_weight, rim_weight) = if is_back {
        n = scale_v3(n, -1.0);
        if has_section {
            (CUTAWAY_INTERIOR_LINEAR, 1.0, 0.04, 0.04)
        } else {
            (base_color, 0.72, 0.18, 0.10)
        }
    } else {
        (base_color, 1.0, 0.18, 0.10)
    };

    let diff_key = dot(n, key_dir).max(0.0);
    let diff_fill = dot(n, fill_dir).max(0.0);
    let diff_rim = dot(n, rim_dir).max(0.0);
    let spec = pow28(dot(n, half_vec).max(0.0)) * spec_weight;
    let hemi = 0.18 + 0.10 * (0.5 * dot(n, basis_up) + 0.5);

    let r = (surf_color[0] * (hemi + 0.72 * diff_key + 0.22 * diff_fill)
        + rim_weight * diff_rim
        + spec)
        * back_dim;
    let g = (surf_color[1] * (hemi + 0.72 * diff_key + 0.24 * diff_fill)
        + (rim_weight * 1.1) * diff_rim
        + spec)
        * back_dim;
    let b = (surf_color[2] * (hemi + 0.70 * diff_key + 0.28 * diff_fill)
        + (rim_weight * 1.3) * diff_rim
        + spec)
        * back_dim;

    [
        linear_to_srgb_u8_lut(r, lut),
        linear_to_srgb_u8_lut(g, lut),
        linear_to_srgb_u8_lut(b, lut),
        255,
    ]
}

#[allow(clippy::too_many_arguments)]
#[inline]
fn shade_pbr_pixel(
    pbr_mat: &PreparedPbrMaterial<'_>,
    n_interp: [f32; 3],
    tangent: [f32; 3],
    bitangent: [f32; 3],
    view_dir: [f32; 3],
    u: f32,
    v: f32,
    vcol: [f32; 4],
    has_vertex_colors: bool,
    has_section: bool,
    key_dir: [f32; 3],
    fill_dir: [f32; 3],
    rim_dir: [f32; 3],
    half_vec: [f32; 3],
    basis_up: [f32; 3],
    lut: &[u8; 16385],
    srgb_to_lin: &[f32; 256],
) -> Option<[u8; 4]> {
    let tex_base = match pbr_mat.base_color_tex {
        Some(tex) => sample_bilinear_srgb(tex, u, v, srgb_to_lin),
        None => [1.0, 1.0, 1.0, 1.0],
    };
    if pbr_mat.alpha_mask && (tex_base[3] * pbr_mat.base_color[3]) < pbr_mat.alpha_cutoff {
        return None;
    }

    let is_back = dot(n_interp, view_dir) < 0.0;
    if is_back && has_section {
        return Some(shade_surface_rgba(
            n_interp,
            view_dir,
            CUTAWAY_INTERIOR_LINEAR,
            ShadingMode::Material,
            true,
            key_dir,
            fill_dir,
            rim_dir,
            half_vec,
            basis_up,
            lut,
        ));
    }

    let mut albedo = [
        pbr_mat.base_color[0] * tex_base[0],
        pbr_mat.base_color[1] * tex_base[1],
        pbr_mat.base_color[2] * tex_base[2],
    ];
    if has_vertex_colors {
        albedo[0] *= vcol[0];
        albedo[1] *= vcol[1];
        albedo[2] *= vcol[2];
    }
    albedo[0] = albedo[0].clamp(0.0, 1.0);
    albedo[1] = albedo[1].clamp(0.0, 1.0);
    albedo[2] = albedo[2].clamp(0.0, 1.0);

    let (roughness, metallic) = if let Some(mr_tex) = pbr_mat.mr_tex {
        let mr = sample_bilinear(mr_tex, u, v);
        (
            (pbr_mat.roughness * mr[1]).clamp(0.04, 1.0),
            (pbr_mat.metallic * mr[2]).clamp(0.0, 1.0),
        )
    } else {
        (
            pbr_mat.roughness.clamp(0.04, 1.0),
            pbr_mat.metallic.clamp(0.0, 1.0),
        )
    };

    let ao = if let Some(occ_tex) = pbr_mat.occlusion_tex {
        let occ = sample_bilinear(occ_tex, u, v)[0];
        (1.0 + pbr_mat.occlusion_strength * (occ - 1.0)).clamp(0.0, 1.0)
    } else {
        1.0
    };

    let mut n = n_interp;
    if let Some(norm_tex) = pbr_mat.normal_tex {
        let ns = sample_bilinear(norm_tex, u, v);
        let tx = (ns[0] * 2.0 - 1.0) * pbr_mat.normal_scale;
        let ty = (ns[1] * 2.0 - 1.0) * pbr_mat.normal_scale;
        let tz = ns[2] * 2.0 - 1.0;
        let t_orth = sub(tangent, scale_v3(n, dot(tangent, n)));
        let (t, b) = if dot(t_orth, t_orth) > 1e-10 {
            let t_unit = normalize(t_orth);
            let b_raw = cross(n, t_unit);
            let sign = if dot(b_raw, bitangent) < 0.0 {
                -1.0
            } else {
                1.0
            };
            (t_unit, scale_v3(b_raw, sign))
        } else {
            (tangent, bitangent)
        };
        n = normalize([
            t[0] * tx + b[0] * ty + n[0] * tz,
            t[1] * tx + b[1] * ty + n[1] * tz,
            t[2] * tx + b[2] * ty + n[2] * tz,
        ]);
    }

    if dot(n, view_dir) < 0.0 {
        n = scale_v3(n, -1.0);
    }
    let back_dim = if is_back && !pbr_mat.double_sided {
        0.82
    } else {
        1.0
    };

    let ndotv = dot(n, view_dir).clamp(0.001, 1.0);
    let f0 = [
        0.04 + (albedo[0] - 0.04) * metallic,
        0.04 + (albedo[1] - 0.04) * metallic,
        0.04 + (albedo[2] - 0.04) * metallic,
    ];
    let alpha = (roughness * roughness).max(0.002);
    let alpha2 = alpha * alpha;
    let k_geo = (roughness + 1.0) * (roughness + 1.0) * 0.125;
    let g_v = ndotv / (ndotv * (1.0 - k_geo) + k_geo);

    let mut rgb = [0.0f32; 3];
    let lights = [
        (key_dir, [2.35f32, 2.30, 2.20]),
        (fill_dir, [0.72f32, 0.78, 0.90]),
        (rim_dir, [0.55f32, 0.62, 0.72]),
    ];
    for (l_dir, l_rgb) in lights {
        let ndotl = dot(n, l_dir).max(0.0);
        if ndotl <= 0.0 {
            continue;
        }
        let h = normalize(add(l_dir, view_dir));
        let ndoth = dot(n, h).max(0.0);
        let vdoth = dot(view_dir, h).clamp(0.0, 1.0);
        let d_denom = ndoth * ndoth * (alpha2 - 1.0) + 1.0;
        let d_ggx = alpha2 / (std::f32::consts::PI * d_denom * d_denom).max(1e-6);
        let g_l = ndotl / (ndotl * (1.0 - k_geo) + k_geo);
        let spec_scalar = (d_ggx * g_v * g_l / (4.0 * ndotv * ndotl).max(1e-4)).min(8.0);
        let om = 1.0 - vdoth;
        let om2 = om * om;
        let f_pow = om2 * om2 * om;
        for c in 0..3 {
            let f = f0[c] + (1.0 - f0[c]) * f_pow;
            let kd = (1.0 - f) * (1.0 - metallic);
            let diff = kd * albedo[c] * std::f32::consts::FRAC_1_PI;
            let spec = f * spec_scalar;
            rgb[c] += (diff + spec) * ndotl * l_rgb[c];
        }
    }

    // Studio hemisphere diffuse ambient + glossy/metallic environment reflection modulated by AO.
    let hemi_t = 0.5 * dot(n, basis_up) + 0.5;
    let hemi_sky = [
        0.24 + 0.18 * hemi_t,
        0.26 + 0.20 * hemi_t,
        0.30 + 0.24 * hemi_t,
    ];
    let refl = sub(scale_v3(n, 2.0 * ndotv), view_dir);
    let refl_up = 0.5 * dot(refl, basis_up) + 0.5;
    let env_rgb = [
        0.16 + 0.34 * refl_up,
        0.18 + 0.38 * refl_up,
        0.22 + 0.44 * refl_up,
    ];
    let omv = 1.0 - ndotv;
    let omv2 = omv * omv;
    let omv5 = omv2 * omv2 * omv;
    let spec_env_atten = 1.0 - 0.55 * roughness;
    for c in 0..3 {
        let amb_diff = albedo[c] * (1.0 - metallic) * hemi_sky[c] * ao;
        let f_env = f0[c] + ((1.0 - roughness).max(f0[c]) - f0[c]) * omv5;
        let amb_spec = f_env * env_rgb[c] * spec_env_atten * ao;
        rgb[c] = (rgb[c] + amb_diff + amb_spec) * back_dim + pbr_mat.emissive_factor[c];
    }

    Some(linear_rgb_to_srgb_rgba(rgb, lut))
}

struct ProjectedTri {
    p0: [f32; 4],
    p1: [f32; 4],
    p2: [f32; 4],
    n0: [f32; 3],
    n1: [f32; 3],
    n2: [f32; 3],
    wpos0: [f32; 3],
    wpos1: [f32; 3],
    wpos2: [f32; 3],
    uv: [[f32; 2]; 3],
    color: [[f32; 4]; 3],
    has_vertex_colors: bool,
    tangent: [f32; 3],
    bitangent: [f32; 3],
    pbr_mat_idx: Option<usize>,
    base_color: [f32; 3],
    inv_area: f32,
    x0: i32,
    x1: i32,
    y0: i32,
    y1: i32,
    max_z: f32,
    flat_rgba: Option<[u8; 4]>,
}

#[allow(clippy::too_many_arguments)]
fn rasterize_tile_buffer(
    dest_height: usize,
    mesh: &PolyMesh,
    triangulation: &mesh_model::Triangulation,
    corner_normals: &[[[f32; 3]; 3]],
    view: CameraView,
    vp: Viewport,
    wireframe: bool,
    shading: ShadingMode,
    materials: &BTreeMap<u32, RenderMaterial>,
    pbr_table: &PreparedPbrTable<'_>,
    margin_scale: f32,
    aa: bool,
    ao: bool,
    perspective: bool,
    section_plane: Option<&ClipPlane>,
    label_gutter: usize,
) -> Option<(Framebuffer, Projection, usize)> {
    rasterize_tile_buffer_custom(
        dest_height,
        mesh,
        triangulation,
        corner_normals,
        view_basis(view),
        &triangulation.mesh.positions,
        vp,
        wireframe,
        shading,
        materials,
        pbr_table,
        margin_scale,
        aa,
        ao,
        perspective,
        section_plane,
        label_gutter,
        None,
        None,
    )
}

#[allow(clippy::too_many_arguments)]
fn rasterize_tile_buffer_custom(
    dest_height: usize,
    mesh: &PolyMesh,
    triangulation: &mesh_model::Triangulation,
    corner_normals: &[[[f32; 3]; 3]],
    basis: Basis,
    fit_positions: &[[f32; 3]],
    vp: Viewport,
    wireframe: bool,
    shading: ShadingMode,
    materials: &BTreeMap<u32, RenderMaterial>,
    pbr_table: &PreparedPbrTable<'_>,
    margin_scale: f32,
    aa: bool,
    ao: bool,
    perspective: bool,
    section_plane: Option<&ClipPlane>,
    label_gutter: usize,
    target_override: Option<[f32; 3]>,
    explicit_dist: Option<f32>,
) -> Option<(Framebuffer, Projection, usize)> {
    if triangulation.mesh.positions.is_empty() || triangulation.mesh.triangles.is_empty() {
        return None;
    }
    let ss = if aa { 2 } else { 1 };
    let gutter = label_gutter.min(vp.w / 3);

    // 1:1 projection for HUD / margin-routed callout overlay alignment.
    let fit_vp_1x = Viewport {
        x0: vp.x0 + gutter,
        y0: vp.y0,
        w: vp.w - 2 * gutter,
        h: vp.h,
    };
    let proj_1x = Projection::fit_with_override(
        &triangulation.mesh.positions,
        fit_positions,
        basis,
        &fit_vp_1x,
        margin_scale,
        perspective,
        target_override,
        explicit_dist,
    );

    // Supersampled tile framebuffer and matching projection derived from proj_1x in O(1).
    let tile_w = vp.w * ss;
    let tile_h = vp.h * ss;
    let mut tile_fb = Framebuffer::new_tile_background(tile_w, tile_h, vp.y0, dest_height, ss);
    let proj = proj_1x.scaled_for_tile(gutter * ss, ss);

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
    let lut = srgb_lut();
    let srgb_to_lin = srgb_to_linear_lut();

    let vp_x_max = tile_w.saturating_sub(1) as i32;
    let vp_y_max = tile_h.saturating_sub(1) as i32;
    let persp_cam_dist = proj.perspective_cam_dist();
    let eye_pos = proj.eye_position();
    let near_plane = proj.near_clip_plane();
    let has_section = section_plane.is_some();
    let need_vcolors = matches!(shading, ShadingMode::Material | ShadingMode::VertexColor);

    let mut cut_segments: Vec<([f32; 3], [f32; 3])> = Vec::new();
    let mut projected_tris: Vec<ProjectedTri> =
        Vec::with_capacity(triangulation.mesh.triangles.len());

    if section_plane.is_none() && near_plane.is_none() {
        // Fast unclipped path: project each unique mesh vertex once (O(V) instead of O(3*T)).
        let preprojected: Vec<[f32; 4]> = triangulation
            .mesh
            .positions
            .iter()
            .map(|&p| proj.project_xyzw(p))
            .collect();
        for (tri_idx, tri) in triangulation.mesh.triangles.iter().enumerate() {
            let i0 = tri[0] as usize;
            let i1 = tri[1] as usize;
            let i2 = tri[2] as usize;
            let p0 = preprojected[i0];
            let p1 = preprojected[i1];
            let p2 = preprojected[i2];

            let area = edge_fn(p0, p1, p2[0], p2[1]);
            if area.abs() < 1e-6 {
                continue;
            }
            let inv_area = 1.0 / area;

            let min_x = p0[0].min(p1[0]).min(p2[0]).floor() as i32;
            let max_x = p0[0].max(p1[0]).max(p2[0]).ceil() as i32;
            let min_y = p0[1].min(p1[1]).min(p2[1]).floor() as i32;
            let max_y = p0[1].max(p1[1]).max(p2[1]).ceil() as i32;

            let x0 = min_x.max(0);
            let x1 = max_x.min(vp_x_max);
            let y0 = min_y.max(0);
            let y1 = max_y.min(vp_y_max);
            if x0 > x1 || y0 > y1 {
                continue;
            }

            let face_id = triangulation.triangle_faces[tri_idx];
            let mat_id = if shading == ShadingMode::Material {
                mesh.faces.get(&face_id).map_or(0, |f| f.material)
            } else {
                0
            };
            let pbr_mat_idx = if shading == ShadingMode::Material {
                pbr_table.idx_for_slot(mat_id)
            } else {
                None
            };
            let base_color = match shading {
                ShadingMode::Clay => CLAY_COLOR,
                ShadingMode::Material => material_color(mat_id, materials),
                ShadingMode::Normals | ShadingMode::VertexColor => [0.5, 0.5, 0.5],
            };

            let uv = triangulation.mesh.corner_uvs[tri_idx];
            let vcol_opt = if need_vcolors {
                triangle_corner_colors(mesh, triangulation, tri_idx)
            } else {
                None
            };
            let (color, has_vertex_colors) = match (shading, vcol_opt) {
                (ShadingMode::VertexColor, Some(c)) => (c, true),
                (ShadingMode::VertexColor, None) => ([FALLBACK_VERTEX_COLOR; 3], false),
                (ShadingMode::Material, Some(c)) => (c, true),
                _ => ([[1.0; 4]; 3], false),
            };

            let wpos0 = triangulation.mesh.positions[i0];
            let wpos1 = triangulation.mesh.positions[i1];
            let wpos2 = triangulation.mesh.positions[i2];
            let [n0, n1, n2] = corner_normals[tri_idx];
            let (tangent, bitangent) = if pbr_mat_idx.is_some() {
                let n_avg = [
                    n0[0] + n1[0] + n2[0],
                    n0[1] + n1[1] + n2[1],
                    n0[2] + n1[2] + n2[2],
                ];
                compute_triangle_tbn(wpos0, wpos1, wpos2, uv[0], uv[1], uv[2], n_avg)
            } else {
                ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0])
            };

            let is_flat = n0 == n1 && n1 == n2;
            let flat_rgba = match shading {
                ShadingMode::VertexColor => {
                    if color[0] == color[1] && color[1] == color[2] {
                        Some(linear_rgb_to_srgb_rgba(
                            [color[0][0], color[0][1], color[0][2]],
                            lut,
                        ))
                    } else {
                        None
                    }
                }
                ShadingMode::Material if pbr_mat_idx.is_some() || has_vertex_colors => None,
                _ if is_flat => Some(shade_surface_rgba(
                    normalize(n0),
                    basis.fwd,
                    base_color,
                    shading,
                    false,
                    key_dir,
                    fill_dir,
                    rim_dir,
                    half_vec,
                    basis.up,
                    lut,
                )),
                _ => None,
            };

            let max_z = p0[2].max(p1[2]).max(p2[2]);
            projected_tris.push(ProjectedTri {
                p0,
                p1,
                p2,
                n0,
                n1,
                n2,
                wpos0,
                wpos1,
                wpos2,
                uv,
                color,
                has_vertex_colors,
                tangent,
                bitangent,
                pbr_mat_idx,
                base_color,
                inv_area,
                x0,
                x1,
                y0,
                y1,
                max_z,
                flat_rgba,
            });
        }
    } else {
        for (tri_idx, tri) in triangulation.mesh.triangles.iter().enumerate() {
            let [n0_in, n1_in, n2_in] = corner_normals[tri_idx];
            let uv_in = triangulation.mesh.corner_uvs[tri_idx];
            let vcol_opt = if need_vcolors {
                triangle_corner_colors(mesh, triangulation, tri_idx)
            } else {
                None
            };
            let (color_in, has_vertex_colors) = match (shading, vcol_opt) {
                (ShadingMode::VertexColor, Some(c)) => (c, true),
                (ShadingMode::VertexColor, None) => ([FALLBACK_VERTEX_COLOR; 3], false),
                (ShadingMode::Material, Some(c)) => (c, true),
                _ => ([[1.0; 4]; 3], false),
            };
            let src_tri = [
                ClipVertex {
                    pos: triangulation.mesh.positions[tri[0] as usize],
                    normal: n0_in,
                    uv: uv_in[0],
                    color: color_in[0],
                },
                ClipVertex {
                    pos: triangulation.mesh.positions[tri[1] as usize],
                    normal: n1_in,
                    uv: uv_in[1],
                    color: color_in[1],
                },
                ClipVertex {
                    pos: triangulation.mesh.positions[tri[2] as usize],
                    normal: n2_in,
                    uv: uv_in[2],
                    color: color_in[2],
                },
            ];

            // Stage 1: Section-plane half-space clipping `(p - origin)·normal <= 0`.
            let (sec_tris, sec_count) = if let Some(plane) = section_plane {
                let clipped = clip_triangle_plane(src_tri, plane);
                if let Some(seg) = clipped.cut_segment {
                    cut_segments.push(seg);
                }
                (clipped.tris, clipped.count)
            } else {
                ([src_tri, src_tri], 1)
            };
            if sec_count == 0 {
                continue;
            }

            let face_id = triangulation.triangle_faces[tri_idx];
            let mat_id = if shading == ShadingMode::Material {
                mesh.faces.get(&face_id).map_or(0, |f| f.material)
            } else {
                0
            };
            let pbr_mat_idx = if shading == ShadingMode::Material {
                pbr_table.idx_for_slot(mat_id)
            } else {
                None
            };
            let base_color = match shading {
                ShadingMode::Clay => CLAY_COLOR,
                ShadingMode::Material => material_color(mat_id, materials),
                ShadingMode::Normals | ShadingMode::VertexColor => [0.5, 0.5, 0.5],
            };
            let (tri_tangent, tri_bitangent) = if pbr_mat_idx.is_some() {
                let n_avg = [
                    n0_in[0] + n1_in[0] + n2_in[0],
                    n0_in[1] + n1_in[1] + n2_in[1],
                    n0_in[2] + n1_in[2] + n2_in[2],
                ];
                compute_triangle_tbn(
                    src_tri[0].pos,
                    src_tri[1].pos,
                    src_tri[2].pos,
                    uv_in[0],
                    uv_in[1],
                    uv_in[2],
                    n_avg,
                )
            } else {
                ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0])
            };

            for sec_tri in &sec_tris[..sec_count] {
                // Stage 2: Perspective near-plane clipping (prevents divide-by-zero / wraparound).
                let (final_tris, final_count) = if let Some(ref np) = near_plane {
                    let clipped = clip_triangle_plane(*sec_tri, np);
                    (clipped.tris, clipped.count)
                } else {
                    ([*sec_tri, *sec_tri], 1)
                };

                for sub_tri in &final_tris[..final_count] {
                    let p0 = proj.project_xyzw(sub_tri[0].pos);
                    let p1 = proj.project_xyzw(sub_tri[1].pos);
                    let p2 = proj.project_xyzw(sub_tri[2].pos);

                    let area = edge_fn(p0, p1, p2[0], p2[1]);
                    if area.abs() < 1e-6 {
                        continue;
                    }
                    let inv_area = 1.0 / area;

                    let min_x = p0[0].min(p1[0]).min(p2[0]).floor() as i32;
                    let max_x = p0[0].max(p1[0]).max(p2[0]).ceil() as i32;
                    let min_y = p0[1].min(p1[1]).min(p2[1]).floor() as i32;
                    let max_y = p0[1].max(p1[1]).max(p2[1]).ceil() as i32;

                    let x0 = min_x.max(0);
                    let x1 = max_x.min(vp_x_max);
                    let y0 = min_y.max(0);
                    let y1 = max_y.min(vp_y_max);
                    if x0 > x1 || y0 > y1 {
                        continue;
                    }

                    let n0 = sub_tri[0].normal;
                    let n1 = sub_tri[1].normal;
                    let n2 = sub_tri[2].normal;
                    let uv = [sub_tri[0].uv, sub_tri[1].uv, sub_tri[2].uv];
                    let color = [sub_tri[0].color, sub_tri[1].color, sub_tri[2].color];
                    let is_flat = n0 == n1 && n1 == n2;
                    let flat_rgba = match shading {
                        ShadingMode::VertexColor => {
                            if color[0] == color[1] && color[1] == color[2] {
                                Some(linear_rgb_to_srgb_rgba(
                                    [color[0][0], color[0][1], color[0][2]],
                                    lut,
                                ))
                            } else {
                                None
                            }
                        }
                        ShadingMode::Material if pbr_mat_idx.is_some() || has_vertex_colors => None,
                        _ if is_flat && (!perspective || shading == ShadingMode::Normals) => {
                            Some(shade_surface_rgba(
                                normalize(n0),
                                basis.fwd,
                                base_color,
                                shading,
                                has_section,
                                key_dir,
                                fill_dir,
                                rim_dir,
                                half_vec,
                                basis.up,
                                lut,
                            ))
                        }
                        _ => None,
                    };

                    let max_z = p0[2].max(p1[2]).max(p2[2]);
                    projected_tris.push(ProjectedTri {
                        p0,
                        p1,
                        p2,
                        n0,
                        n1,
                        n2,
                        wpos0: sub_tri[0].pos,
                        wpos1: sub_tri[1].pos,
                        wpos2: sub_tri[2].pos,
                        uv,
                        color,
                        has_vertex_colors,
                        tangent: tri_tangent,
                        bitangent: tri_bitangent,
                        pbr_mat_idx,
                        base_color,
                        inv_area,
                        x0,
                        x1,
                        y0,
                        y1,
                        max_z,
                        flat_rgba,
                    });
                }
            }
        }
    }

    // Front-to-back sort so early-Z rejects occluded back-hemisphere pixels before shading.
    projected_tris.sort_by(|a, b| b.max_z.total_cmp(&a.max_z));

    let mut fg_y0 = tile_h;
    let mut fg_y1 = 0usize;
    let mut has_fg = false;

    for tri in &projected_tris {
        fg_y0 = fg_y0.min(tri.y0 as usize);
        fg_y1 = fg_y1.max(tri.y1 as usize);
        has_fg = true;
        let p0 = tri.p0;
        let p1 = tri.p1;
        let p2 = tri.p2;
        let inv_area = tri.inv_area;
        let dw0_dx = (p2[1] - p1[1]) * inv_area;
        let dw1_dx = (p0[1] - p2[1]) * inv_area;
        let dw2_dx = -(dw0_dx + dw1_dx);
        let dz_dx = dw0_dx * (p0[2] - p2[2]) + dw1_dx * (p1[2] - p2[2]);
        let max_dx = (tri.x1 - tri.x0) as f32;
        let px_ref = tri.x0 as f32 + 0.5;

        for py_i in tri.y0..=tri.y1 {
            let py = py_i as f32 + 0.5;
            let w0_base = edge_fn(p1, p2, px_ref, py) * inv_area;
            let w1_base = edge_fn(p2, p0, px_ref, py) * inv_area;
            let w2_base = 1.0 - w0_base - w1_base;

            // Analytical per-scanline X-clipping from the 3 linear edge inequalities.
            let mut t_min = 0.0f32;
            let mut t_max = max_dx;
            let mut visible = true;
            for (a, b) in [(w0_base, dw0_dx), (w1_base, dw1_dx), (w2_base, dw2_dx)] {
                if b > 1e-12 {
                    let bound = (-1e-5 - a) / b;
                    if bound > t_min {
                        t_min = bound;
                    }
                } else if b < -1e-12 {
                    let bound = (-1e-5 - a) / b;
                    if bound < t_max {
                        t_max = bound;
                    }
                } else if a < -1e-5 {
                    visible = false;
                    break;
                }
            }
            if !visible || t_min > t_max + 1e-4 {
                continue;
            }
            let sx0 = tri.x0 + (t_min.clamp(0.0, max_dx).floor() as i32);
            let sx1 = tri.x0 + (t_max.clamp(0.0, max_dx).ceil() as i32).min(tri.x1 - tri.x0);
            if sx0 > sx1 {
                continue;
            }

            let px_start = sx0 as f32 + 0.5;
            let mut w0 = edge_fn(p1, p2, px_start, py) * inv_area;
            let mut w1 = edge_fn(p2, p0, px_start, py) * inv_area;
            let row = py_i as usize * tile_fb.width;
            let x_start = sx0 as usize;
            let x_end = sx1 as usize;
            let depth_span = &mut tile_fb.depth[row + x_start..=row + x_end];
            let rgba_pixels = tile_fb.rgba[(row + x_start) * 4..(row + x_end + 1) * 4]
                .as_chunks_mut::<4>()
                .0;

            if let Some(flat_rgba) = tri.flat_rgba {
                if let Some(cam_dist) = persp_cam_dist {
                    for (depth_slot, px) in depth_span.iter_mut().zip(rgba_pixels.iter_mut()) {
                        let w2 = 1.0 - w0 - w1;
                        if w0 >= -1e-5 && w1 >= -1e-5 && w2 >= -1e-5 {
                            let inv_w = w0 * p0[3] + w1 * p1[3] + w2 * p2[3];
                            if inv_w > 1e-12 {
                                let z = cam_dist - (1.0 / inv_w);
                                if z > *depth_slot {
                                    *depth_slot = z;
                                    *px = flat_rgba;
                                }
                            }
                        }
                        w0 += dw0_dx;
                        w1 += dw1_dx;
                    }
                } else {
                    let mut z = w0 * p0[2] + w1 * p1[2] + (1.0 - w0 - w1) * p2[2];
                    for (depth_slot, px) in depth_span.iter_mut().zip(rgba_pixels.iter_mut()) {
                        let w2 = 1.0 - w0 - w1;
                        if w0 >= -1e-5 && w1 >= -1e-5 && w2 >= -1e-5 && z > *depth_slot {
                            *depth_slot = z;
                            *px = flat_rgba;
                        }
                        w0 += dw0_dx;
                        w1 += dw1_dx;
                        z += dz_dx;
                    }
                }
            } else {
                let n0 = tri.n0;
                let n1 = tri.n1;
                let n2 = tri.n2;
                let wpos0 = tri.wpos0;
                let wpos1 = tri.wpos1;
                let wpos2 = tri.wpos2;
                let mut z_ortho = w0 * p0[2] + w1 * p1[2] + (1.0 - w0 - w1) * p2[2];

                for (depth_slot, px) in depth_span.iter_mut().zip(rgba_pixels.iter_mut()) {
                    let w2 = 1.0 - w0 - w1;
                    if w0 >= -1e-5 && w1 >= -1e-5 && w2 >= -1e-5 {
                        let depth_bary = if let Some(cam_dist) = persp_cam_dist {
                            let q0 = w0 * p0[3];
                            let q1 = w1 * p1[3];
                            let q2 = w2 * p2[3];
                            let inv_w = q0 + q1 + q2;
                            if inv_w > 1e-12 {
                                let cam_z = 1.0 / inv_w;
                                Some((cam_dist - cam_z, q0 * cam_z, q1 * cam_z, q2 * cam_z))
                            } else {
                                None
                            }
                        } else {
                            Some((z_ortho, w0, w1, w2))
                        };

                        if let Some((z, b0, b1, b2)) = depth_bary
                            && z > *depth_slot
                        {
                            if shading == ShadingMode::VertexColor {
                                *depth_slot = z;
                                let cr = b0 * tri.color[0][0]
                                    + b1 * tri.color[1][0]
                                    + b2 * tri.color[2][0];
                                let cg = b0 * tri.color[0][1]
                                    + b1 * tri.color[1][1]
                                    + b2 * tri.color[2][1];
                                let cb = b0 * tri.color[0][2]
                                    + b1 * tri.color[1][2]
                                    + b2 * tri.color[2][2];
                                *px = linear_rgb_to_srgb_rgba([cr, cg, cb], lut);
                            } else if shading == ShadingMode::Material
                                && let Some(pbr_idx) = tri.pbr_mat_idx
                            {
                                let n = normalize([
                                    b0 * n0[0] + b1 * n1[0] + b2 * n2[0],
                                    b0 * n0[1] + b1 * n1[1] + b2 * n2[1],
                                    b0 * n0[2] + b1 * n1[2] + b2 * n2[2],
                                ]);
                                let view_dir = if let Some(eye) = eye_pos {
                                    let wp = [
                                        b0 * wpos0[0] + b1 * wpos1[0] + b2 * wpos2[0],
                                        b0 * wpos0[1] + b1 * wpos1[1] + b2 * wpos2[1],
                                        b0 * wpos0[2] + b1 * wpos1[2] + b2 * wpos2[2],
                                    ];
                                    normalize(sub(eye, wp))
                                } else {
                                    basis.fwd
                                };
                                let u = b0 * tri.uv[0][0] + b1 * tri.uv[1][0] + b2 * tri.uv[2][0];
                                let v = b0 * tri.uv[0][1] + b1 * tri.uv[1][1] + b2 * tri.uv[2][1];
                                let vcol = if tri.has_vertex_colors {
                                    [
                                        b0 * tri.color[0][0]
                                            + b1 * tri.color[1][0]
                                            + b2 * tri.color[2][0],
                                        b0 * tri.color[0][1]
                                            + b1 * tri.color[1][1]
                                            + b2 * tri.color[2][1],
                                        b0 * tri.color[0][2]
                                            + b1 * tri.color[1][2]
                                            + b2 * tri.color[2][2],
                                        b0 * tri.color[0][3]
                                            + b1 * tri.color[1][3]
                                            + b2 * tri.color[2][3],
                                    ]
                                } else {
                                    [1.0, 1.0, 1.0, 1.0]
                                };
                                if let Some(shaded) = shade_pbr_pixel(
                                    &pbr_table.materials[pbr_idx],
                                    n,
                                    tri.tangent,
                                    tri.bitangent,
                                    view_dir,
                                    u,
                                    v,
                                    vcol,
                                    tri.has_vertex_colors,
                                    has_section,
                                    key_dir,
                                    fill_dir,
                                    rim_dir,
                                    half_vec,
                                    basis.up,
                                    lut,
                                    srgb_to_lin,
                                ) {
                                    *depth_slot = z;
                                    *px = shaded;
                                }
                            } else {
                                *depth_slot = z;
                                let n = normalize([
                                    b0 * n0[0] + b1 * n1[0] + b2 * n2[0],
                                    b0 * n0[1] + b1 * n1[1] + b2 * n2[1],
                                    b0 * n0[2] + b1 * n1[2] + b2 * n2[2],
                                ]);
                                let view_dir = if let Some(eye) = eye_pos {
                                    let wp = [
                                        b0 * wpos0[0] + b1 * wpos1[0] + b2 * wpos2[0],
                                        b0 * wpos0[1] + b1 * wpos1[1] + b2 * wpos2[1],
                                        b0 * wpos0[2] + b1 * wpos1[2] + b2 * wpos2[2],
                                    ];
                                    normalize(sub(eye, wp))
                                } else {
                                    basis.fwd
                                };
                                let surf_base =
                                    if shading == ShadingMode::Material && tri.has_vertex_colors {
                                        let cr = b0 * tri.color[0][0]
                                            + b1 * tri.color[1][0]
                                            + b2 * tri.color[2][0];
                                        let cg = b0 * tri.color[0][1]
                                            + b1 * tri.color[1][1]
                                            + b2 * tri.color[2][1];
                                        let cb = b0 * tri.color[0][2]
                                            + b1 * tri.color[1][2]
                                            + b2 * tri.color[2][2];
                                        [
                                            tri.base_color[0] * cr,
                                            tri.base_color[1] * cg,
                                            tri.base_color[2] * cb,
                                        ]
                                    } else {
                                        tri.base_color
                                    };
                                *px = shade_surface_rgba(
                                    n,
                                    view_dir,
                                    surf_base,
                                    shading,
                                    has_section,
                                    key_dir,
                                    fill_dir,
                                    rim_dir,
                                    half_vec,
                                    basis.up,
                                    lut,
                                );
                            }
                        }
                    }
                    w0 += dw0_dx;
                    w1 += dw1_dx;
                    z_ortho += dz_dx;
                }
            }
        }
    }

    // Shared depth-tested 3D segment drawer (handles section & perspective near clipping).
    // Uses fixed-point alpha_256 (>> 8) and incremental stepping to avoid per-pixel divisions.
    let draw_segment_3d = |fb: &mut Framebuffer,
                           mut a: [f32; 3],
                           mut b: [f32; 3],
                           rgb: [u8; 3],
                           alpha_256: u16,
                           z_bias: f32,
                           thick: bool,
                           clip_section: bool| {
        if clip_section && let Some(plane) = section_plane {
            let Some((ca, cb)) = clip_segment_plane(a, b, plane) else {
                return;
            };
            a = ca;
            b = cb;
        }
        if let Some(ref np) = near_plane {
            let Some((ca, cb)) = clip_segment_plane(a, b, np) else {
                return;
            };
            a = ca;
            b = cb;
        }
        let pa = proj.project_xyzw(a);
        let pb = proj.project_xyzw(b);
        let dx = pb[0] - pa[0];
        let dy = pb[1] - pa[1];
        let steps = dx.abs().max(dy.abs()).ceil() as i32;
        if steps <= 0 {
            return;
        }
        let inv = 1.0 / steps as f32;
        let dx_step = dx * inv;
        let dy_step = dy * inv;
        let inv_256 = 256 - alpha_256;
        let r_term = u16::from(rgb[0]) * alpha_256;
        let g_term = u16::from(rgb[1]) * alpha_256;
        let b_term = u16::from(rgb[2]) * alpha_256;
        let stamps: &[(i32, i32)] = if thick {
            &[(0, 0), (1, 0), (0, 1), (-1, 0), (0, -1)]
        } else if ss >= 2 {
            &[(0, 0), (1, 0), (0, 1)]
        } else {
            &[(0, 0)]
        };
        let mut fx = pa[0];
        let mut fy = pa[1];
        if let Some(cam_dist) = persp_cam_dist {
            let dinv_w_step = (pb[3] - pa[3]) * inv;
            let mut inv_w = pa[3];
            for _ in 0..=steps {
                if inv_w > 1e-12 {
                    let sx = fx.floor() as i32;
                    let sy = fy.floor() as i32;
                    let z = cam_dist - (1.0 / inv_w) + z_bias;
                    for &(ox, oy) in stamps {
                        let px = sx + ox;
                        let py = sy + oy;
                        if px < 0 || px > vp_x_max || py < 0 || py > vp_y_max {
                            continue;
                        }
                        let idx = py as usize * fb.width + px as usize;
                        if z >= fb.depth[idx] {
                            let p_idx = idx * 4;
                            fb.rgba[p_idx] =
                                ((u16::from(fb.rgba[p_idx]) * inv_256 + r_term) >> 8) as u8;
                            fb.rgba[p_idx + 1] =
                                ((u16::from(fb.rgba[p_idx + 1]) * inv_256 + g_term) >> 8) as u8;
                            fb.rgba[p_idx + 2] =
                                ((u16::from(fb.rgba[p_idx + 2]) * inv_256 + b_term) >> 8) as u8;
                            fb.rgba[p_idx + 3] = 255;
                        }
                    }
                }
                fx += dx_step;
                fy += dy_step;
                inv_w += dinv_w_step;
            }
        } else {
            let dz_step = (pb[2] - pa[2]) * inv;
            let mut z = pa[2] + z_bias;
            for _ in 0..=steps {
                let sx = fx.floor() as i32;
                let sy = fy.floor() as i32;
                for &(ox, oy) in stamps {
                    let px = sx + ox;
                    let py = sy + oy;
                    if px < 0 || px > vp_x_max || py < 0 || py > vp_y_max {
                        continue;
                    }
                    let idx = py as usize * fb.width + px as usize;
                    if z >= fb.depth[idx] {
                        let p_idx = idx * 4;
                        fb.rgba[p_idx] =
                            ((u16::from(fb.rgba[p_idx]) * inv_256 + r_term) >> 8) as u8;
                        fb.rgba[p_idx + 1] =
                            ((u16::from(fb.rgba[p_idx + 1]) * inv_256 + g_term) >> 8) as u8;
                        fb.rgba[p_idx + 2] =
                            ((u16::from(fb.rgba[p_idx + 2]) * inv_256 + b_term) >> 8) as u8;
                        fb.rgba[p_idx + 3] = 255;
                    }
                }
                fx += dx_step;
                fy += dy_step;
                z += dz_step;
            }
        }
    };

    if wireframe {
        let z_bias = proj.depth_span * 0.004;
        if !mesh.edges.is_empty() {
            for edge in mesh.edges.values() {
                if let (Some(&a), Some(&b)) = (
                    mesh.vertices.get(&edge.vertices[0]),
                    mesh.vertices.get(&edge.vertices[1]),
                ) {
                    draw_segment_3d(&mut tile_fb, a, b, [18, 24, 32], 166, z_bias, false, true);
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
                                draw_segment_3d(
                                    &mut tile_fb,
                                    a,
                                    b,
                                    [18, 24, 32],
                                    166,
                                    z_bias,
                                    false,
                                    true,
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    // Bright cutaway cut-edge contour lines along the section-plane intersection segments.
    if !cut_segments.is_empty() {
        let cut_bias = proj.depth_span * 0.012;
        for (a, b) in cut_segments {
            draw_segment_3d(
                &mut tile_fb,
                a,
                b,
                CUTAWAY_EDGE_RGB,
                243,
                cut_bias,
                true,
                false,
            );
        }
    }

    // Downsample 2x2 -> 1x1 BEFORE SSAO so AO runs on 4x fewer pixels & 4x smaller depth buffer.
    let (mut out_fb, fg_range_1x) = if ss >= 2 {
        let fg_1x = has_fg.then(|| (fg_y0 / 2, (fg_y1 / 2).min(vp.h.saturating_sub(1))));
        (tile_fb.downsample_2x2(), fg_1x)
    } else {
        let fg_1x = has_fg.then(|| (fg_y0, fg_y1.min(vp.h.saturating_sub(1))));
        (tile_fb, fg_1x)
    };

    // Screen-Space Cavity / Ambient Occlusion pass at 1x resolution (skip for unlit world normals and vcolor).
    if ao && !matches!(shading, ShadingMode::Normals | ShadingMode::VertexColor) {
        apply_ssao(&mut out_fb, &proj_1x, fg_range_1x);
    }

    Some((out_fb, proj_1x, 1))
}

#[allow(clippy::too_many_arguments)]
fn rasterize_tile(
    dest_fb: &mut Framebuffer,
    mesh: &PolyMesh,
    triangulation: &mesh_model::Triangulation,
    corner_normals: &[[[f32; 3]; 3]],
    view: CameraView,
    vp: Viewport,
    wireframe: bool,
    shading: ShadingMode,
    materials: &BTreeMap<u32, RenderMaterial>,
    pbr_table: &PreparedPbrTable<'_>,
    margin_scale: f32,
    aa: bool,
    ao: bool,
    perspective: bool,
    section_plane: Option<&ClipPlane>,
    label_gutter: usize,
) -> Option<Projection> {
    let (tile_fb, proj_1x, ss) = rasterize_tile_buffer(
        dest_fb.height,
        mesh,
        triangulation,
        corner_normals,
        view,
        vp,
        wireframe,
        shading,
        materials,
        pbr_table,
        margin_scale,
        aa,
        ao,
        perspective,
        section_plane,
        label_gutter,
    )?;
    dest_fb.blit_tile(&tile_fb, vp, ss);
    Some(proj_1x)
}

fn encode_png(fb: &Framebuffer) -> Result<Vec<u8>> {
    let mut png_bytes = Vec::with_capacity(fb.width * fb.height);
    {
        let mut encoder = png::Encoder::new(&mut png_bytes, fb.width as u32, fb.height as u32);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_compression(png::Compression::Fast);
        let mut writer = encoder.write_header()?;
        writer.write_image_data(&fb.rgba)?;
    }
    Ok(png_bytes)
}

fn point_in_any_rect(x: i32, y: i32, rects: &[[i32; 4]]) -> bool {
    rects
        .iter()
        .any(|r| x >= r[0] && x < r[0] + r[2] && y >= r[1] && y < r[1] + r[3])
}

fn head_closeup_fit_corners(positions: &[[f32; 3]], bounds: ([f32; 3], [f32; 3])) -> [[f32; 3]; 8] {
    let (lo, hi) = bounds;
    let height = (hi[2] - lo[2]).max(1e-4);
    let z_lo = hi[2] - 0.38 * height;
    let z_hi = hi[2];
    let x_mid = 0.5 * (lo[0] + hi[0]);
    let max_half_x = 0.34 * height;

    let mut ux_lo = f32::INFINITY;
    let mut ux_hi = f32::NEG_INFINITY;
    let mut uy_lo = f32::INFINITY;
    let mut uy_hi = f32::NEG_INFINITY;
    let mut matched = false;
    for &p in positions {
        if p[2] >= z_lo && (p[0] - x_mid).abs() <= max_half_x {
            ux_lo = ux_lo.min(p[0]);
            ux_hi = ux_hi.max(p[0]);
            uy_lo = uy_lo.min(p[1]);
            uy_hi = uy_hi.max(p[1]);
            matched = true;
        }
    }

    let (mut fx_lo, mut fx_hi, mut fy_lo, mut fy_hi) = if matched {
        (ux_lo, ux_hi, uy_lo, uy_hi)
    } else {
        (
            lo[0].max(x_mid - max_half_x),
            hi[0].min(x_mid + max_half_x),
            lo[1],
            hi[1],
        )
    };

    let min_half = 0.14 * height;
    if fx_hi - fx_lo < 2.0 * min_half {
        let cx = 0.5 * (fx_lo + fx_hi);
        fx_lo = cx - min_half;
        fx_hi = cx + min_half;
    }
    if fy_hi - fy_lo < 2.0 * min_half {
        let cy = 0.5 * (fy_lo + fy_hi);
        fy_lo = cy - min_half;
        fy_hi = cy + min_half;
    }

    [
        [fx_lo, fy_lo, z_lo],
        [fx_hi, fy_lo, z_lo],
        [fx_lo, fy_hi, z_lo],
        [fx_hi, fy_hi, z_lo],
        [fx_lo, fy_lo, z_hi],
        [fx_hi, fy_lo, z_hi],
        [fx_lo, fy_hi, z_hi],
        [fx_hi, fy_hi, z_hi],
    ]
}

fn draw_turnaround_centerline(
    fb: &mut Framebuffer,
    proj: &Projection,
    vp: Viewport,
    bounds: ([f32; 3], [f32; 3]),
    occupied: &[[i32; 4]],
) {
    let (lo, hi) = bounds;
    let y_mid = 0.5 * (lo[1] + hi[1]);
    let top = proj.project([0.0, y_mid, hi[2]]);
    let bot = proj.project([0.0, y_mid, lo[2]]);
    let cx = (0.5 * (top[0] + bot[0])).round() as i32;
    let vx0 = vp.x0 as i32;
    let vx1 = (vp.x0 + vp.w) as i32;
    let vy0 = vp.y0 as i32;
    let vy1 = (vp.y0 + vp.h) as i32;
    if cx < vx0 + 4 || cx > vx1 - 4 {
        return;
    }
    let y_start = (top[1].min(bot[1]).floor() as i32 - 6).max(vy0 + 3);
    let y_end = (top[1].max(bot[1]).ceil() as i32 + 6).min(vy1 - 3);
    for y in y_start..=y_end {
        if (y - y_start) % 8 < 4 && !point_in_any_rect(cx, y, occupied) {
            fb.blend_pixel(cx, y, [112, 196, 240], 110);
        }
    }
}

fn draw_turnaround_height_ruler(
    fb: &mut Framebuffer,
    proj: &Projection,
    vp: Viewport,
    bounds: ([f32; 3], [f32; 3]),
    show_fraction_labels: bool,
    occupied: &[[i32; 4]],
) {
    let (lo, hi) = bounds;
    let height = hi[2] - lo[2];
    if !height.is_finite() || height <= 1e-6 || vp.w < 64 || vp.h < 64 {
        return;
    }
    let x_mid = 0.5 * (lo[0] + hi[0]);
    let y_mid = 0.5 * (lo[1] + hi[1]);
    let mut tick_ys = [0.0f32; 9];
    for (k, slot) in tick_ys.iter_mut().enumerate() {
        let z = lo[2] + height * (k as f32 / 8.0);
        *slot = proj.project([x_mid, y_mid, z])[1];
    }

    let vx0 = vp.x0 as i32;
    let vx1 = (vp.x0 + vp.w) as i32;
    let vy0 = vp.y0 as i32;
    let vy1 = (vp.y0 + vp.h) as i32;
    let rx = vx0 + 5;
    let spine_top = (tick_ys[8].min(tick_ys[0]).round() as i32).clamp(vy0 + 3, vy1 - 3);
    let spine_bot = (tick_ys[0].max(tick_ys[8]).round() as i32).clamp(vy0 + 3, vy1 - 3);
    for y in spine_top..=spine_bot {
        if !point_in_any_rect(rx, y, occupied) {
            fb.blend_pixel(rx, y, [132, 168, 204], 150);
        }
    }

    let step_px = (tick_ys[0] - tick_ys[8]).abs() / 8.0;
    let mut last_label_y: Option<i32> = None;

    for (k, &ty_f) in tick_ys.iter().enumerate() {
        let ty = ty_f.round() as i32;
        if ty < vy0 + 3 || ty > vy1 - 3 {
            continue;
        }
        let is_ground = k == 0;
        let is_major = k == 0 || k == 4 || k == 8;
        let tick_len = if is_major { 6 } else { 4 };
        let tick_rgb = if is_ground {
            [242, 206, 118]
        } else if is_major {
            [194, 224, 250]
        } else {
            [142, 178, 212]
        };

        let (guide_rgb, guide_alpha) = if is_ground {
            ([228, 188, 96], 88u8)
        } else if is_major {
            ([132, 182, 224], 46u8)
        } else {
            ([126, 162, 198], 24u8)
        };
        for x in (rx + tick_len + 1)..(vx1 - 4) {
            if (is_ground || (x - rx) % 4 < 2) && !point_in_any_rect(x, ty, occupied) {
                fb.blend_pixel(x, ty, guide_rgb, guide_alpha);
            }
        }

        for dx in 0..=tick_len {
            let px = rx + dx;
            if !point_in_any_rect(px, ty, occupied) {
                fb.blend_pixel(px, ty, tick_rgb, 210);
            }
        }

        let should_label = if show_fraction_labels {
            if vp.w >= 150 && step_px >= 10.5 {
                true
            } else if vp.w >= 110 && step_px >= 7.5 {
                k.is_multiple_of(2)
            } else {
                is_major
            }
        } else if vp.w >= 150 && step_px >= 12.0 {
            k.is_multiple_of(2)
        } else {
            is_major
        };

        if should_label && vp.w >= 96 {
            let label = if show_fraction_labels && vp.w >= 128 {
                format!("{k}/8")
            } else {
                format!("{k}")
            };
            let (lw, lh) = measure_text(&label, 1);
            let lx = rx + tick_len + 3;
            let ly = (ty - lh / 2).clamp(vy0 + 3, vy1 - lh - 3);
            let label_rect = [lx - 1, ly - 1, lw + 2, lh + 2];
            let overlaps_occ = occupied.iter().any(|&occ| rects_overlap(label_rect, occ));
            let overlaps_prev = last_label_y.is_some_and(|prev| (ly - prev).abs() < lh + 2);
            if !overlaps_occ && !overlaps_prev && lx + lw < vx1 - 4 {
                fb.fill_rect_alpha(lx - 1, ly - 1, lw + 2, lh + 2, [14, 18, 26], 165);
                fb.draw_text(lx, ly, &label, tick_rgb, 1);
                last_label_y = Some(ly);
            }
        }
    }
}

pub fn render_character_turnaround_png(
    mesh: &PolyMesh,
    opts: &RenderOptions<'_>,
) -> Result<RenderOutput> {
    if !(MIN_SIZE..=MAX_SIZE).contains(&opts.size) {
        return Err(format!("render_preview size must be in {MIN_SIZE}..={MAX_SIZE}").into());
    }
    let clip_plane = match opts.section_plane {
        Some((origin, normal)) => Some(ClipPlane::new(origin, normal)?),
        None => None,
    };

    let (triangulation, corner_normals) =
        mesh_model::shading::triangulate_with_corner_normals(mesh)?;
    let decoded_textures = if opts.shading == ShadingMode::Material {
        decode_referenced_textures(opts.pbr_materials, opts.embedded_textures)
    } else {
        BTreeMap::new()
    };
    let pbr_table = if opts.shading == ShadingMode::Material {
        PreparedPbrTable::build(opts.pbr_materials, &decoded_textures)
    } else {
        PreparedPbrTable::empty()
    };
    let bounds = mesh_bounds(mesh);
    let dim_header = format_bounds_header(bounds);

    let width = opts.size as usize;
    let height = opts.size as usize;
    let has_geometry =
        !triangulation.mesh.positions.is_empty() && !triangulation.mesh.triangles.is_empty();
    let mut fb = if has_geometry {
        Framebuffer::new_unfilled_canvas(width, height)
    } else {
        Framebuffer::new(width, height)
    };
    let has_labels = opts.labels && !opts.role_labels.is_empty();
    let margin_scale = if opts.annotate || has_labels {
        1.28
    } else {
        1.15
    };

    let half_w = width / 2;
    let half_h = height / 2;
    let head_corners = bounds.map(|b| head_closeup_fit_corners(&triangulation.mesh.positions, b));

    #[derive(Clone, Copy)]
    struct TurnaroundPanel {
        badge: &'static str,
        basis: Basis,
        vp: Viewport,
        is_head_closeup: bool,
        show_dims: bool,
        show_centerline: bool,
        ruler_mode: Option<bool>,
        show_triad: bool,
        show_labels: bool,
    }

    let panels = [
        TurnaroundPanel {
            badge: "FRONT",
            basis: character_front_basis(),
            vp: Viewport {
                x0: 0,
                y0: 0,
                w: half_w,
                h: half_h,
            },
            is_head_closeup: false,
            show_dims: true,
            show_centerline: true,
            ruler_mode: Some(true),
            show_triad: false,
            show_labels: has_labels,
        },
        TurnaroundPanel {
            badge: "SIDE",
            basis: view_basis(CameraView::Right),
            vp: Viewport {
                x0: half_w,
                y0: 0,
                w: width - half_w,
                h: half_h,
            },
            is_head_closeup: false,
            show_dims: false,
            show_centerline: false,
            ruler_mode: Some(false),
            show_triad: false,
            show_labels: false,
        },
        TurnaroundPanel {
            badge: "BACK",
            basis: character_back_basis(),
            vp: Viewport {
                x0: 0,
                y0: half_h,
                w: half_w,
                h: height - half_h,
            },
            is_head_closeup: false,
            show_dims: false,
            show_centerline: true,
            ruler_mode: None,
            show_triad: true,
            show_labels: false,
        },
        TurnaroundPanel {
            badge: "3/4 HEAD",
            basis: head_three_quarter_basis(),
            vp: Viewport {
                x0: half_w,
                y0: half_h,
                w: width - half_w,
                h: height - half_h,
            },
            is_head_closeup: true,
            show_dims: false,
            show_centerline: false,
            ruler_mode: None,
            show_triad: true,
            show_labels: false,
        },
    ];

    let tri_ref = &triangulation;
    let norm_ref = &corner_normals;
    let pbr_ref = &pbr_table;
    let clip_ref = clip_plane.as_ref();
    let head_corners_ref = head_corners.as_ref();

    let render_panel = |panel: TurnaroundPanel| {
        let fit_positions: &[[f32; 3]] = if panel.is_head_closeup {
            match head_corners_ref {
                Some(corners) => corners.as_slice(),
                None => tri_ref.mesh.positions.as_slice(),
            }
        } else {
            tri_ref.mesh.positions.as_slice()
        };
        let panel_margin = if panel.is_head_closeup {
            if opts.annotate { 1.22 } else { 1.12 }
        } else {
            margin_scale
        };
        let gutter = label_gutter_px(panel.vp, panel.show_labels);
        rasterize_tile_buffer_custom(
            height,
            mesh,
            tri_ref,
            norm_ref,
            panel.basis,
            fit_positions,
            panel.vp,
            opts.wireframe,
            opts.shading,
            opts.materials,
            pbr_ref,
            panel_margin,
            opts.aa,
            opts.ao,
            opts.perspective,
            clip_ref,
            gutter,
            None,
            None,
        )
    };

    let rendered_panels: [Option<(Framebuffer, Projection, usize)>; 4] = std::thread::scope(|s| {
        let h1 = s.spawn(|| render_panel(panels[1]));
        let h2 = s.spawn(|| render_panel(panels[2]));
        let h3 = s.spawn(|| render_panel(panels[3]));
        let p0 = render_panel(panels[0]);
        [
            p0,
            h1.join()
                .expect("character_turnaround render thread panicked"),
            h2.join()
                .expect("character_turnaround render thread panicked"),
            h3.join()
                .expect("character_turnaround render thread panicked"),
        ]
    });

    for (panel, rendered) in panels.into_iter().zip(rendered_panels) {
        let proj = rendered.map(|(tile_fb, proj_1x, ss)| {
            fb.blit_tile(&tile_fb, panel.vp, ss);
            draw_debug_overlays(
                &mut fb,
                &proj_1x,
                panel.vp,
                opts.overlays,
                &opts.overlay_data,
                bounds,
                opts.annotate,
            );
            proj_1x
        });
        let mut occupied = Vec::new();
        if opts.annotate {
            let (bw, bh) = fb.draw_badge(
                panel.vp.x0 as i32 + 6,
                panel.vp.y0 as i32 + 6,
                panel.badge,
                [245, 248, 252],
                [15, 20, 28],
                215,
                Some([96, 118, 148]),
                1,
            );
            occupied.push([
                panel.vp.x0 as i32 + 4,
                panel.vp.y0 as i32 + 4,
                bw + 4,
                bh + 4,
            ]);
            if panel.show_dims
                && let Some(header) = &dim_header
            {
                let (tw, _) = measure_text(header, 1);
                let dw = tw + 8;
                let dx = (panel.vp.x0 + panel.vp.w) as i32 - dw - 6;
                if dx > panel.vp.x0 as i32 + bw + 10 {
                    let (dbw, dbh) = fb.draw_badge(
                        dx,
                        panel.vp.y0 as i32 + 6,
                        header,
                        [190, 224, 255],
                        [15, 20, 28],
                        210,
                        Some([78, 118, 160]),
                        1,
                    );
                    occupied.push([dx - 2, panel.vp.y0 as i32 + 4, dbw + 4, dbh + 4]);
                }
            }
            if panel.show_triad {
                occupied.push(draw_axis_triad(&mut fb, panel.basis, panel.vp));
            }
            if let (Some(p), Some(b)) = (proj.as_ref(), bounds) {
                if panel.show_centerline {
                    draw_turnaround_centerline(&mut fb, p, panel.vp, b, &occupied);
                }
                if let Some(show_fraction_labels) = panel.ruler_mode {
                    draw_turnaround_height_ruler(
                        &mut fb,
                        p,
                        panel.vp,
                        b,
                        show_fraction_labels,
                        &occupied,
                    );
                }
            }
        }
        if panel.show_labels
            && let Some(ref p) = proj
        {
            let _ = draw_role_callouts(&mut fb, p, panel.vp, opts.role_labels, &mut occupied);
        }
    }

    fb.draw_divider_vline(half_w);
    fb.draw_divider_hline(half_h);
    fb.draw_divider_hline(0);
    if height > 1 {
        fb.draw_divider_hline(height - 1);
    }
    fb.draw_divider_vline(0);
    if width > 1 {
        fb.draw_divider_vline(width - 1);
    }

    let png_bytes = encode_png(&fb)?;
    Ok(RenderOutput {
        png_bytes,
        width: opts.size,
        height: opts.size,
        view: CameraView::CharacterTurnaround.as_str(),
        triangle_count: triangulation.mesh.triangles.len(),
        vertex_count: mesh.vertices.len(),
        bounds,
    })
}

fn bounds_to_corners(bounds: ([f32; 3], [f32; 3])) -> [[f32; 3]; 8] {
    let (lo, hi) = bounds;
    [
        [lo[0], lo[1], lo[2]],
        [hi[0], lo[1], lo[2]],
        [lo[0], hi[1], lo[2]],
        [hi[0], hi[1], lo[2]],
        [lo[0], lo[1], hi[2]],
        [hi[0], lo[1], hi[2]],
        [lo[0], hi[1], hi[2]],
        [hi[0], hi[1], hi[2]],
    ]
}

fn expression_head_fit_corners(
    meshes: &[&PolyMesh],
    neutral_bounds: ([f32; 3], [f32; 3]),
) -> [[f32; 3]; 8] {
    let (lo, hi) = neutral_bounds;
    let height = (hi[2] - lo[2]).max(1e-4);
    let z_lo = hi[2] - 0.22 * height;
    let z_hi = hi[2];
    let x_mid = 0.5 * (lo[0] + hi[0]);
    let max_half_x = 0.28 * height;

    let mut ux_lo = f32::INFINITY;
    let mut ux_hi = f32::NEG_INFINITY;
    let mut uy_lo = f32::INFINITY;
    let mut uy_hi = f32::NEG_INFINITY;
    let mut uz_hi = z_hi;
    let mut matched = false;
    for m in meshes {
        for &p in m.vertices.values() {
            if p[2] >= z_lo && (p[0] - x_mid).abs() <= max_half_x {
                ux_lo = ux_lo.min(p[0]);
                ux_hi = ux_hi.max(p[0]);
                uy_lo = uy_lo.min(p[1]);
                uy_hi = uy_hi.max(p[1]);
                uz_hi = uz_hi.max(p[2]);
                matched = true;
            }
        }
    }

    if !matched {
        let fallback_positions: Vec<[f32; 3]> = meshes[0].vertices.values().copied().collect();
        return head_closeup_fit_corners(&fallback_positions, neutral_bounds);
    }

    let mut fx_lo = ux_lo;
    let mut fx_hi = ux_hi;
    let mut fy_lo = uy_lo;
    let mut fy_hi = uy_hi;
    let min_half = 0.10 * height;
    if fx_hi - fx_lo < 2.0 * min_half {
        let cx = 0.5 * (fx_lo + fx_hi);
        fx_lo = cx - min_half;
        fx_hi = cx + min_half;
    }
    if fy_hi - fy_lo < 2.0 * min_half {
        let cy = 0.5 * (fy_lo + fy_hi);
        fy_lo = cy - min_half;
        fy_hi = cy + min_half;
    }

    bounds_to_corners(([fx_lo, fy_lo, z_lo], [fx_hi, fy_hi, uz_hi]))
}

fn select_expression_morphs(
    skin: &mesh_model::character_skin::Definition,
    requested: Option<&[String]>,
) -> Vec<String> {
    if let Some(names) = requested
        && !names.is_empty()
    {
        return names.iter().take(3).cloned().collect();
    }
    const PREFERRED: &[&str] = &[
        "smile",
        "snarl",
        "shock",
        "blink_l",
        "mouth_open",
        "cheek_puff",
    ];
    let mut selected = Vec::with_capacity(3);
    for &pref in PREFERRED {
        if selected.len() == 3 {
            break;
        }
        if let Some(target) = skin
            .morph_targets
            .iter()
            .find(|m| m.name.eq_ignore_ascii_case(pref))
            && !selected.contains(&target.name)
        {
            selected.push(target.name.clone());
        }
    }
    for target in &skin.morph_targets {
        if selected.len() == 3 {
            break;
        }
        if !selected.contains(&target.name) {
            selected.push(target.name.clone());
        }
    }
    selected
}

#[allow(clippy::too_many_arguments)]
fn render_four_mesh_sheet_png(
    view: CameraView,
    panel_meshes: [&PolyMesh; 4],
    panel_badges: [&str; 4],
    panel_bases: [Basis; 4],
    unified_fit_corners: Option<[[f32; 3]; 8]>,
    neutral_bounds: Option<([f32; 3], [f32; 3])>,
    panel_margin: f32,
    opts: &RenderOptions<'_>,
) -> Result<RenderOutput> {
    if !(MIN_SIZE..=MAX_SIZE).contains(&opts.size) {
        return Err(format!("render_preview size must be in {MIN_SIZE}..={MAX_SIZE}").into());
    }
    let clip_plane = match opts.section_plane {
        Some((origin, normal)) => Some(ClipPlane::new(origin, normal)?),
        None => None,
    };

    let decoded_textures = if opts.shading == ShadingMode::Material {
        decode_referenced_textures(opts.pbr_materials, opts.embedded_textures)
    } else {
        BTreeMap::new()
    };
    let pbr_table = if opts.shading == ShadingMode::Material {
        PreparedPbrTable::build(opts.pbr_materials, &decoded_textures)
    } else {
        PreparedPbrTable::empty()
    };

    let width = opts.size as usize;
    let height = opts.size as usize;
    let half_w = width / 2;
    let half_h = height / 2;
    let viewports = [
        Viewport {
            x0: 0,
            y0: 0,
            w: half_w,
            h: half_h,
        },
        Viewport {
            x0: half_w,
            y0: 0,
            w: width - half_w,
            h: half_h,
        },
        Viewport {
            x0: 0,
            y0: half_h,
            w: half_w,
            h: height - half_h,
        },
        Viewport {
            x0: half_w,
            y0: half_h,
            w: width - half_w,
            h: height - half_h,
        },
    ];

    let pbr_ref = &pbr_table;
    let clip_ref = clip_plane.as_ref();
    let fit_corners_ref = unified_fit_corners.as_ref();

    type RenderedTile = (Framebuffer, Projection, usize);
    type SheetPanelResult = std::result::Result<(usize, Option<RenderedTile>), String>;

    let render_one = |idx: usize| -> SheetPanelResult {
        let m = panel_meshes[idx];
        let (triangulation, corner_normals) =
            mesh_model::shading::triangulate_with_corner_normals(m).map_err(|e| e.to_string())?;
        let tri_count = triangulation.mesh.triangles.len();
        let fit_positions: &[[f32; 3]] = match fit_corners_ref {
            Some(corners) => corners.as_slice(),
            None => triangulation.mesh.positions.as_slice(),
        };
        let rendered = rasterize_tile_buffer_custom(
            height,
            m,
            &triangulation,
            &corner_normals,
            panel_bases[idx],
            fit_positions,
            viewports[idx],
            opts.wireframe,
            opts.shading,
            opts.materials,
            pbr_ref,
            panel_margin,
            opts.aa,
            opts.ao,
            opts.perspective,
            clip_ref,
            0,
            None,
            None,
        );
        Ok((tri_count, rendered))
    };

    let rendered_panels: [SheetPanelResult; 4] = std::thread::scope(|s| {
        let h1 = s.spawn(|| render_one(1));
        let h2 = s.spawn(|| render_one(2));
        let h3 = s.spawn(|| render_one(3));
        let p0 = render_one(0);
        [
            p0,
            h1.join().expect("four-panel sheet render thread panicked"),
            h2.join().expect("four-panel sheet render thread panicked"),
            h3.join().expect("four-panel sheet render thread panicked"),
        ]
    });

    let mut parsed_panels = Vec::with_capacity(4);
    for res in rendered_panels {
        parsed_panels.push(res?);
    }

    let triangle_count = parsed_panels[0].0;
    let has_geometry = parsed_panels.iter().any(|(_, r)| r.is_some());
    let mut fb = if has_geometry {
        Framebuffer::new_unfilled_canvas(width, height)
    } else {
        Framebuffer::new(width, height)
    };
    let dim_header = format_bounds_header(neutral_bounds);

    for (idx, (_, rendered)) in parsed_panels.into_iter().enumerate() {
        let vp = viewports[idx];
        if let Some((tile_fb, proj_1x, ss)) = rendered {
            fb.blit_tile(&tile_fb, vp, ss);
            draw_debug_overlays(
                &mut fb,
                &proj_1x,
                vp,
                opts.overlays,
                &opts.overlay_data,
                neutral_bounds,
                opts.annotate,
            );
        }
        if opts.annotate {
            let (bw, _) = fb.draw_badge(
                vp.x0 as i32 + 6,
                vp.y0 as i32 + 6,
                panel_badges[idx],
                [245, 248, 252],
                [15, 20, 28],
                215,
                Some([96, 118, 148]),
                1,
            );
            if idx == 0
                && let Some(header) = &dim_header
            {
                let (tw, _) = measure_text(header, 1);
                let dw = tw + 8;
                let dx = (vp.x0 + vp.w) as i32 - dw - 6;
                if dx > vp.x0 as i32 + bw + 10 {
                    fb.draw_badge(
                        dx,
                        vp.y0 as i32 + 6,
                        header,
                        [190, 224, 255],
                        [15, 20, 28],
                        210,
                        Some([78, 118, 160]),
                        1,
                    );
                }
            }
            if idx == 3 {
                let _ = draw_axis_triad(&mut fb, panel_bases[idx], vp);
            }
        }
    }

    fb.draw_divider_vline(half_w);
    fb.draw_divider_hline(half_h);
    fb.draw_divider_hline(0);
    if height > 1 {
        fb.draw_divider_hline(height - 1);
    }
    fb.draw_divider_vline(0);
    if width > 1 {
        fb.draw_divider_vline(width - 1);
    }

    let png_bytes = encode_png(&fb)?;
    Ok(RenderOutput {
        png_bytes,
        width: opts.size,
        height: opts.size,
        view: view.as_str(),
        triangle_count,
        vertex_count: panel_meshes[0].vertices.len(),
        bounds: neutral_bounds,
    })
}

/// Renders a 2x2 facial expression critique sheet: `NEUTRAL` (TL) plus up to 3 morphed
/// head closeups (TR, BL, BR) using unified tight upper-head framing across all 4 panels.
pub fn render_expression_sheet_png(
    mesh: &PolyMesh,
    skin: &mesh_model::character_skin::Definition,
    morph_names: Option<&[String]>,
    opts: &RenderOptions<'_>,
) -> Result<RenderOutput> {
    let selected = select_expression_morphs(skin, morph_names);
    let mut morphed_meshes = Vec::with_capacity(selected.len());
    let mut morphed_badges = Vec::with_capacity(selected.len());
    for morph_name in &selected {
        let weights = BTreeMap::from([(morph_name.clone(), 1.0_f32)]);
        let deformed = mesh_model::character_skin::evaluate_skinned_mesh_for_preview(
            mesh, skin, None, None, &weights,
        )?;
        let badge = format!(
            "{} 1.0",
            truncate_ascii(&morph_name.to_ascii_uppercase(), 14)
        );
        morphed_meshes.push(deformed);
        morphed_badges.push(badge);
    }

    let head_basis = head_three_quarter_basis();
    let fallback_views: [(&str, Basis); 3] = [
        (
            "3/4 L",
            basis_from_eye([-0.78, 1.15, 0.32], [0.0, 0.0, 1.0]),
        ),
        ("3/4 R", head_basis),
        ("FRONT", character_front_basis()),
    ];

    let mut panel_meshes = [mesh; 4];
    let mut panel_badges_owned = [
        "NEUTRAL".to_owned(),
        String::new(),
        String::new(),
        String::new(),
    ];
    let mut panel_bases = [head_basis; 4];

    let mut fallback_idx = 0usize;
    for slot in 0..3 {
        if slot < morphed_meshes.len() {
            panel_meshes[slot + 1] = &morphed_meshes[slot];
            panel_badges_owned[slot + 1] = morphed_badges[slot].clone();
            panel_bases[slot + 1] = head_basis;
        } else {
            let (label, basis) = fallback_views[fallback_idx];
            fallback_idx += 1;
            panel_meshes[slot + 1] = mesh;
            panel_badges_owned[slot + 1] = label.to_owned();
            panel_bases[slot + 1] = basis;
        }
    }

    let neutral_bounds = mesh_bounds(mesh);
    let fit_corners = neutral_bounds.map(|b| expression_head_fit_corners(&panel_meshes, b));
    let panel_margin = if opts.annotate { 1.22 } else { 1.12 };
    let badge_refs = [
        panel_badges_owned[0].as_str(),
        panel_badges_owned[1].as_str(),
        panel_badges_owned[2].as_str(),
        panel_badges_owned[3].as_str(),
    ];

    render_four_mesh_sheet_png(
        CameraView::ExpressionSheet,
        panel_meshes,
        badge_refs,
        panel_bases,
        fit_corners,
        neutral_bounds,
        panel_margin,
        opts,
    )
}

/// Renders a 2x2 animation pose critique sheet: `BIND` (TL) plus clip samples at 25%, 50%,
/// and 75% duration (TR, BL, BR) using unified full-body camera bounds across all 4 panels.
pub fn render_pose_sheet_png(
    mesh: &PolyMesh,
    skin: &mesh_model::character_skin::Definition,
    clip_name: Option<&str>,
    opts: &RenderOptions<'_>,
) -> Result<RenderOutput> {
    let clip = match clip_name {
        Some(name) => skin
            .clips
            .iter()
            .find(|c| c.name == name)
            .ok_or_else(|| format!("unknown animation clip '{name}'"))?,
        None => skin
            .clips
            .first()
            .ok_or("pose_sheet requires at least one animation clip on the active skin")?,
    };

    let first_t = clip.keys.first().map_or(0.0, |k| k.time);
    let last_t = clip.keys.last().map_or(first_t, |k| k.time);
    let dur = (last_t - first_t).max(0.0);
    let clip_upper = clip.name.to_ascii_uppercase();
    let clip_short = truncate_ascii(clip_upper.strip_suffix("_CYCLE").unwrap_or(&clip_upper), 12);

    let empty_morphs = BTreeMap::new();
    let sample_specs = [(0.25_f32, "25%"), (0.50_f32, "50%"), (0.75_f32, "75%")];
    let mut posed_meshes = Vec::with_capacity(3);
    let mut posed_badges = Vec::with_capacity(3);
    for (frac, pct) in sample_specs {
        let t = first_t + frac * dur;
        let deformed = mesh_model::character_skin::evaluate_skinned_mesh_for_preview(
            mesh,
            skin,
            Some(&clip.name),
            Some(t),
            &empty_morphs,
        )?;
        posed_meshes.push(deformed);
        posed_badges.push(format!("{clip_short} {pct}"));
    }

    let panel_meshes = [mesh, &posed_meshes[0], &posed_meshes[1], &posed_meshes[2]];
    let neutral_bounds = mesh_bounds(mesh);
    let unified_bounds = {
        let mut lo = [f32::INFINITY; 3];
        let mut hi = [f32::NEG_INFINITY; 3];
        let mut any = false;
        for m in &panel_meshes {
            if let Some((mlo, mhi)) = mesh_bounds(m) {
                for k in 0..3 {
                    lo[k] = lo[k].min(mlo[k]);
                    hi[k] = hi[k].max(mhi[k]);
                }
                any = true;
            }
        }
        any.then_some((lo, hi))
    };
    let fit_corners = unified_bounds.map(bounds_to_corners);
    let basis = view_basis(CameraView::ThreeQuarter);
    let panel_margin = if opts.annotate { 1.24 } else { 1.14 };
    let badge_refs = [
        "BIND",
        posed_badges[0].as_str(),
        posed_badges[1].as_str(),
        posed_badges[2].as_str(),
    ];

    render_four_mesh_sheet_png(
        CameraView::PoseSheet,
        panel_meshes,
        badge_refs,
        [basis; 4],
        fit_corners,
        neutral_bounds,
        panel_margin,
        opts,
    )
}

struct ResolvedCamera {
    basis: Basis,
    target_override: Option<[f32; 3]>,
    explicit_dist: Option<f32>,
    fit_positions_override: Option<Vec<[f32; 3]>>,
    badge_override: Option<&'static str>,
    focus_badge: Option<String>,
}

fn pad_focus_bounds(lo: [f32; 3], hi: [f32; 3], mesh_radius: f32) -> ([f32; 3], [f32; 3]) {
    let mut min_b = [lo[0].min(hi[0]), lo[1].min(hi[1]), lo[2].min(hi[2])];
    let mut max_b = [lo[0].max(hi[0]), lo[1].max(hi[1]), lo[2].max(hi[2])];
    let extents = [
        max_b[0] - min_b[0],
        max_b[1] - min_b[1],
        max_b[2] - min_b[2],
    ];
    let max_ext = extents[0].max(extents[1]).max(extents[2]);
    let min_pad = (max_ext * 0.15).max(mesh_radius * 0.08).max(1e-3);
    for k in 0..3 {
        let pad = (extents[k] * 0.08).max(if extents[k] < min_pad {
            min_pad * 0.5
        } else {
            0.0
        });
        min_b[k] -= pad;
        max_b[k] += pad;
    }
    (min_b, max_b)
}

fn basis_from_look_dir(eye_vec: [f32; 3]) -> Basis {
    let fwd = normalize(eye_vec);
    let world_up = if fwd[2].abs() > 0.995 {
        [0.0, 1.0, 0.0]
    } else {
        [0.0, 0.0, 1.0]
    };
    basis_from_eye(eye_vec, world_up)
}

fn validate_and_resolve_camera(
    camera: &CameraOverride,
    default_view: CameraView,
    mesh_bounds: Option<([f32; 3], [f32; 3])>,
    role_labels: &[RoleLabel],
) -> Result<ResolvedCamera> {
    if let Some(eye) = camera.camera_eye
        && !eye.iter().all(|c| c.is_finite())
    {
        return Err(RenderError::InvalidArgument(
            "camera_eye coordinates must be finite".into(),
        ));
    }
    if let Some(target) = camera.camera_target
        && !target.iter().all(|c| c.is_finite())
    {
        return Err(RenderError::InvalidArgument(
            "camera_target coordinates must be finite".into(),
        ));
    }
    if let Some((lo, hi)) = camera.focus_bounds
        && (!lo.iter().all(|c| c.is_finite()) || !hi.iter().all(|c| c.is_finite()))
    {
        return Err(RenderError::InvalidArgument(
            "focus_bounds coordinates must be finite".into(),
        ));
    }
    if camera
        .focus_positions
        .iter()
        .any(|p| !p.iter().all(|c| c.is_finite()))
    {
        return Err(RenderError::InvalidArgument(
            "focus_positions coordinates must be finite".into(),
        ));
    }

    let mesh_radius = mesh_bounds
        .map(|(lo, hi)| {
            let d = sub(hi, lo);
            (0.5 * dot(d, d).sqrt()).max(1e-3)
        })
        .unwrap_or(1.0);
    let mesh_center = mesh_bounds
        .map(|(lo, hi)| {
            [
                0.5 * (lo[0] + hi[0]),
                0.5 * (lo[1] + hi[1]),
                0.5 * (lo[2] + hi[2]),
            ]
        })
        .unwrap_or([0.0; 3]);

    let focus_box: Option<([f32; 3], [f32; 3])> = if let Some((lo, hi)) = camera.focus_bounds {
        Some(pad_focus_bounds(lo, hi, mesh_radius))
    } else if !camera.focus_positions.is_empty() {
        let mut lo = [f32::INFINITY; 3];
        let mut hi = [f32::NEG_INFINITY; 3];
        for p in &camera.focus_positions {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        Some(pad_focus_bounds(lo, hi, mesh_radius))
    } else if let Some(role) = &camera.focus_role {
        let needle = role.trim().trim_start_matches('$');
        role_labels
            .iter()
            .find(|lbl| lbl.name.trim().trim_start_matches('$') == needle)
            .map(|lbl| {
                let r = (mesh_radius * 0.25).max(0.05);
                let lo = [
                    lbl.position[0] - r,
                    lbl.position[1] - r,
                    lbl.position[2] - r,
                ];
                let hi = [
                    lbl.position[0] + r,
                    lbl.position[1] + r,
                    lbl.position[2] + r,
                ];
                (lo, hi)
            })
    } else {
        None
    };

    let fit_positions_override = focus_box.map(|b| bounds_to_corners(b).to_vec());
    let fit_center = focus_box
        .map(|(lo, hi)| {
            [
                0.5 * (lo[0] + hi[0]),
                0.5 * (lo[1] + hi[1]),
                0.5 * (lo[2] + hi[2]),
            ]
        })
        .unwrap_or(mesh_center);

    let focus_badge = camera.focus_role.as_deref().map(|r| {
        let trimmed = r.trim();
        let prefixed = if trimmed.starts_with('$') {
            trimmed.to_owned()
        } else {
            format!("${trimmed}")
        };
        truncate_ascii(&prefixed, 16)
    });

    match (camera.camera_eye, camera.camera_target) {
        (Some(eye), Some(target)) => {
            let eye_vec = sub(eye, target);
            let dist = dot(eye_vec, eye_vec).sqrt();
            if !dist.is_finite() || dist <= 1e-6 {
                return Err(RenderError::InvalidArgument(
                    "camera_eye and camera_target must not coincide".into(),
                ));
            }
            Ok(ResolvedCamera {
                basis: basis_from_look_dir(eye_vec),
                target_override: Some(target),
                explicit_dist: Some(dist),
                fit_positions_override,
                badge_override: Some("CUSTOM"),
                focus_badge,
            })
        }
        (Some(eye), None) => {
            let eye_vec = sub(eye, fit_center);
            let dist = dot(eye_vec, eye_vec).sqrt();
            if !dist.is_finite() || dist <= 1e-6 {
                return Err(RenderError::InvalidArgument(
                    "camera_eye coincides with target center".into(),
                ));
            }
            Ok(ResolvedCamera {
                basis: basis_from_look_dir(eye_vec),
                target_override: Some(fit_center),
                explicit_dist: Some(dist),
                fit_positions_override,
                badge_override: Some("CUSTOM"),
                focus_badge,
            })
        }
        (None, Some(target)) => Ok(ResolvedCamera {
            basis: view_basis(default_view),
            target_override: Some(target),
            explicit_dist: None,
            fit_positions_override,
            badge_override: Some("CUSTOM"),
            focus_badge,
        }),
        (None, None) => Ok(ResolvedCamera {
            basis: view_basis(default_view),
            target_override: None,
            explicit_dist: None,
            fit_positions_override,
            badge_override: None,
            focus_badge,
        }),
    }
}

pub fn render_png(mesh: &PolyMesh, opts: &RenderOptions<'_>) -> Result<RenderOutput> {
    if opts.view == CameraView::CharacterTurnaround {
        return render_character_turnaround_png(mesh, opts);
    }
    if opts.view == CameraView::ExpressionSheet {
        return Err(
            "expression_sheet view requires an active character skin; call render_expression_sheet_png"
                .into(),
        );
    }
    if opts.view == CameraView::PoseSheet {
        return Err(
            "pose_sheet view requires an active character skin; call render_pose_sheet_png".into(),
        );
    }
    if !(MIN_SIZE..=MAX_SIZE).contains(&opts.size) {
        return Err(format!("render_preview size must be in {MIN_SIZE}..={MAX_SIZE}").into());
    }
    let clip_plane = match opts.section_plane {
        Some((origin, normal)) => Some(ClipPlane::new(origin, normal)?),
        None => None,
    };

    let (triangulation, corner_normals) =
        mesh_model::shading::triangulate_with_corner_normals(mesh)?;
    let decoded_textures = if opts.shading == ShadingMode::Material {
        decode_referenced_textures(opts.pbr_materials, opts.embedded_textures)
    } else {
        BTreeMap::new()
    };
    let pbr_table = if opts.shading == ShadingMode::Material {
        PreparedPbrTable::build(opts.pbr_materials, &decoded_textures)
    } else {
        PreparedPbrTable::empty()
    };
    let bounds = mesh_bounds(mesh);
    let resolved_cam =
        validate_and_resolve_camera(&opts.camera, opts.view, bounds, opts.role_labels)?;
    let dim_header = format_bounds_header(bounds);

    let width = opts.size as usize;
    let height = opts.size as usize;
    let has_geometry =
        !triangulation.mesh.positions.is_empty() && !triangulation.mesh.triangles.is_empty();
    let mut fb = if has_geometry {
        Framebuffer::new_unfilled_canvas(width, height)
    } else {
        Framebuffer::new(width, height)
    };
    let has_labels = opts.labels && !opts.role_labels.is_empty();
    let margin_scale = if opts.annotate || has_labels {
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
        let tri_ref = &triangulation;
        let norm_ref = &corner_normals;
        let pbr_ref = &pbr_table;
        let clip_ref = clip_plane.as_ref();
        let fit_override_slice = resolved_cam.fit_positions_override.as_deref();
        let cam_ref = &resolved_cam;
        let render_one = |(sub_view, vp, _show_dims): (CameraView, Viewport, bool)| {
            let tile_has_labels = has_labels && sub_view == CameraView::ThreeQuarter;
            let gutter = label_gutter_px(vp, tile_has_labels);
            let fit_positions = fit_override_slice.unwrap_or(&tri_ref.mesh.positions);
            let (tile_basis, tile_target, tile_dist) =
                if sub_view == CameraView::ThreeQuarter && opts.camera.has_custom_look() {
                    (
                        cam_ref.basis,
                        cam_ref.target_override,
                        cam_ref.explicit_dist,
                    )
                } else {
                    (view_basis(sub_view), opts.camera.camera_target, None)
                };
            rasterize_tile_buffer_custom(
                height,
                mesh,
                tri_ref,
                norm_ref,
                tile_basis,
                fit_positions,
                vp,
                opts.wireframe,
                opts.shading,
                opts.materials,
                pbr_ref,
                margin_scale,
                opts.aa,
                opts.ao,
                opts.perspective,
                clip_ref,
                gutter,
                tile_target,
                tile_dist,
            )
        };
        let rendered_quads: [Option<(Framebuffer, Projection, usize)>; 4] =
            if width * height >= 256 * 256 {
                std::thread::scope(|s| {
                    let h1 = s.spawn(|| render_one(quads[1]));
                    let h2 = s.spawn(|| render_one(quads[2]));
                    let h3 = s.spawn(|| render_one(quads[3]));
                    let q0 = render_one(quads[0]);
                    [
                        q0,
                        h1.join().expect("quad_sheet render thread panicked"),
                        h2.join().expect("quad_sheet render thread panicked"),
                        h3.join().expect("quad_sheet render thread panicked"),
                    ]
                })
            } else {
                quads.map(render_one)
            };
        for ((sub_view, vp, show_dims), rendered) in quads.into_iter().zip(rendered_quads) {
            let tile_has_labels = has_labels && sub_view == CameraView::ThreeQuarter;
            let proj = rendered.map(|(tile_fb, proj_1x, ss)| {
                fb.blit_tile(&tile_fb, vp, ss);
                draw_debug_overlays(
                    &mut fb,
                    &proj_1x,
                    vp,
                    opts.overlays,
                    &opts.overlay_data,
                    bounds,
                    opts.annotate,
                );
                proj_1x
            });
            let mut occupied = Vec::new();
            if opts.annotate {
                let tile_badge =
                    if sub_view == CameraView::ThreeQuarter && opts.camera.has_custom_look() {
                        "CUSTOM"
                    } else {
                        sub_view.badge_label()
                    };
                let (bw, bh) = fb.draw_badge(
                    vp.x0 as i32 + 6,
                    vp.y0 as i32 + 6,
                    tile_badge,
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
                let triad_basis = proj
                    .as_ref()
                    .map_or_else(|| view_basis(sub_view), |p| p.basis);
                occupied.push(draw_axis_triad(&mut fb, triad_basis, vp));
            }
            if tile_has_labels && let Some(ref p) = proj {
                let _ = draw_role_callouts(&mut fb, p, vp, opts.role_labels, &mut occupied);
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
        let gutter = label_gutter_px(vp, has_labels);
        let fit_positions = resolved_cam
            .fit_positions_override
            .as_deref()
            .unwrap_or(&triangulation.mesh.positions);
        let rendered = rasterize_tile_buffer_custom(
            fb.height,
            mesh,
            &triangulation,
            &corner_normals,
            resolved_cam.basis,
            fit_positions,
            vp,
            opts.wireframe,
            opts.shading,
            opts.materials,
            &pbr_table,
            margin_scale,
            opts.aa,
            opts.ao,
            opts.perspective,
            clip_plane.as_ref(),
            gutter,
            resolved_cam.target_override,
            resolved_cam.explicit_dist,
        );
        let proj = rendered.map(|(tile_fb, proj_1x, ss)| {
            fb.blit_tile(&tile_fb, vp, ss);
            draw_debug_overlays(
                &mut fb,
                &proj_1x,
                vp,
                opts.overlays,
                &opts.overlay_data,
                bounds,
                opts.annotate,
            );
            proj_1x
        });
        let mut occupied = Vec::new();
        if opts.annotate {
            let text_scale = if opts.size >= 384 { 2 } else { 1 };
            let primary_badge = resolved_cam
                .badge_override
                .unwrap_or_else(|| opts.view.badge_label());
            let (bw, bh) = fb.draw_badge(
                8,
                8,
                primary_badge,
                [245, 248, 252],
                [15, 20, 28],
                210,
                Some([96, 114, 140]),
                text_scale,
            );
            occupied.push([6, 6, bw + 4, bh + 4]);
            let mut left_badge_right = 8 + bw;
            if let Some(focus_tag) = &resolved_cam.focus_badge {
                let (fw, fh) = fb.draw_badge(
                    left_badge_right + 6,
                    8,
                    focus_tag,
                    [198, 246, 213],
                    [20, 48, 34],
                    220,
                    Some([82, 196, 134]),
                    1,
                );
                occupied.push([left_badge_right + 4, 6, fw + 4, fh + 4]);
                left_badge_right += 6 + fw;
            }
            if clip_plane.is_some() {
                let (cw, ch) = fb.draw_badge(
                    left_badge_right + 6,
                    8,
                    "CUT",
                    [255, 206, 188],
                    [62, 22, 18],
                    220,
                    Some([224, 108, 80]),
                    1,
                );
                occupied.push([left_badge_right + 4, 6, cw + 4, ch + 4]);
                left_badge_right += 6 + cw;
            }
            if let Some(header) = &dim_header {
                let dim_scale = 1;
                let (tw, _) = measure_text(header, dim_scale);
                let dw = tw + 8;
                let dx = width as i32 - dw - 8;
                if dx > left_badge_right + 6 {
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
            occupied.push(draw_axis_triad(&mut fb, resolved_cam.basis, vp));
        }
        if has_labels && let Some(ref p) = proj {
            let _ = draw_role_callouts(&mut fb, p, vp, opts.role_labels, &mut occupied);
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

pub fn render_variant_grid_png(tiles: &[VariantTile<'_>], tile_size: u32) -> Result<RenderResult> {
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
    let empty_pbr = PreparedPbrTable::empty();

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

            let render_view = if matches!(
                tile.view,
                CameraView::QuadSheet
                    | CameraView::CharacterTurnaround
                    | CameraView::ExpressionSheet
                    | CameraView::PoseSheet
            ) {
                CameraView::ThreeQuarter
            } else {
                tile.view
            };
            let _ = rasterize_tile(
                &mut fb,
                mesh,
                &triangulation,
                &corner_normals,
                render_view,
                vp,
                tile.wireframe,
                tile.shading,
                &empty_materials,
                &empty_pbr,
                1.30,
                false,
                true,
                false,
                None,
                0,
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

#[cfg(test)]
mod tests {
    use super::*;
    use mesh_model::{Operation, Primitive};

    fn make_box(size: [f32; 3]) -> PolyMesh {
        let plan = mesh_model::plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box { size }),
        )
        .expect("box plan");
        mesh_model::evaluate_reference(&plan).expect("box mesh")
    }

    fn make_pocketed_box() -> PolyMesh {
        let base = make_box([2.0, 2.0, 2.0]);
        let top_faces = mesh_model::select_normal(&base, [0.0, 0.0, 1.0], 0.99).expect("top");
        let top = top_faces[0];
        let inset_plan = mesh_model::plan(
            &base,
            &Operation::Inset {
                face: top,
                distance: 0.35,
            },
        )
        .expect("inset plan");
        let inset_mesh = mesh_model::evaluate_reference(&inset_plan).expect("inset mesh");
        let cap_face = inset_plan.output_roles["cap"][0];
        let ext_plan = mesh_model::plan(
            &inset_mesh,
            &Operation::Extrude {
                faces: vec![cap_face],
                offset: [0.0, 0.0, -0.7],
            },
        )
        .expect("pocket extrude plan");
        mesh_model::evaluate_reference(&ext_plan).expect("pocket mesh")
    }

    fn decode_rgba(png_bytes: &[u8]) -> (u32, u32, Vec<u8>) {
        let decoder = png::Decoder::new(std::io::Cursor::new(png_bytes));
        let mut reader = decoder.read_info().expect("valid png header");
        let mut buf = vec![0u8; reader.output_buffer_size().expect("png output buffer size")];
        let info = reader.next_frame(&mut buf).expect("valid png frame");
        buf.truncate(info.buffer_size());
        (info.width, info.height, buf)
    }

    #[test]
    fn ssaa_and_ao_render_valid_png_with_non_uniform_shading() {
        let mesh = make_pocketed_box();
        let opts_ao = RenderOptions {
            size: 192,
            wireframe: true,
            annotate: false,
            aa: true,
            ao: true,
            ..Default::default()
        };
        let out_ao = render_png(&mesh, &opts_ao).expect("render with aa+ao");
        assert_eq!(&out_ao.png_bytes[0..8], b"\x89PNG\r\n\x1a\n");
        let (w, h, rgba_ao) = decode_rgba(&out_ao.png_bytes);
        assert_eq!((w, h), (192, 192));

        let mut unique_luma = std::collections::BTreeSet::new();
        for px in rgba_ao.as_chunks::<4>().0 {
            let luma = (u16::from(px[0]) + u16::from(px[1]) + u16::from(px[2])) / 3;
            unique_luma.insert(luma);
        }
        assert!(
            unique_luma.len() > 24,
            "expected rich non-uniform shading, got only {} distinct luma levels",
            unique_luma.len()
        );

        // Verify AO actually darkens recessed pocket creases compared to AO disabled.
        let opts_no_ao = RenderOptions {
            ao: false,
            ..opts_ao
        };
        let out_no_ao = render_png(&mesh, &opts_no_ao).expect("render without ao");
        let (_, _, rgba_no_ao) = decode_rgba(&out_no_ao.png_bytes);
        let darkened_pixels = rgba_ao
            .as_chunks::<4>()
            .0
            .iter()
            .zip(rgba_no_ao.as_chunks::<4>().0.iter())
            .filter(|(a, b)| a[0] < b[0] && a[1] < b[1] && a[2] < b[2])
            .count();
        assert!(
            darkened_pixels > 20,
            "expected SSAO to darken recessed pocket creases, darkened_pixels={darkened_pixels}"
        );
    }

    #[test]
    fn perspective_camera_renders_valid_png() {
        let mesh = make_box([2.0, 1.5, 1.2]);
        let out = render_png(
            &mesh,
            &RenderOptions {
                size: 160,
                wireframe: true,
                perspective: true,
                aa: true,
                ao: true,
                ..Default::default()
            },
        )
        .expect("perspective render");
        assert_eq!(&out.png_bytes[0..8], b"\x89PNG\r\n\x1a\n");
        let (w, h, rgba) = decode_rgba(&out.png_bytes);
        assert_eq!((w, h), (160, 160));
        // Confirm non-background foreground geometry was drawn.
        let fg_pixels = rgba
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|px| px[0] > 70 || px[1] > 70 || px[2] > 70)
            .count();
        assert!(
            fg_pixels > 500,
            "expected visible box in perspective render"
        );
    }

    #[test]
    fn section_plane_clips_box_and_exposes_coral_interior() {
        let mesh = make_box([2.0, 2.0, 2.0]);
        let out = render_png(
            &mesh,
            &RenderOptions {
                size: 192,
                view: CameraView::ThreeQuarter,
                wireframe: true,
                annotate: false,
                aa: true,
                ao: true,
                section_plane: Some(([0.0, 0.0, 0.0], [1.0, 0.0, 0.0])),
                ..Default::default()
            },
        )
        .expect("section_plane render");
        assert_eq!(&out.png_bytes[0..8], b"\x89PNG\r\n\x1a\n");
        let (w, h, rgba) = decode_rgba(&out.png_bytes);
        assert_eq!((w, h), (192, 192));

        // Warm coral-terracotta interior pixels have strong red channel well above green & blue.
        let coral_pixels = rgba
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|px| {
                let r = i32::from(px[0]);
                let g = i32::from(px[1]);
                let b = i32::from(px[2]);
                r >= 120 && (r - g) >= 45 && (r - b) >= 60
            })
            .count();
        assert!(
            coral_pixels > 400,
            "expected exposed coral cutaway interior pixels, got {coral_pixels}"
        );
    }

    #[test]
    fn margin_routed_callouts_render_cleanly_without_overlap() {
        let shortened = shorten_role_labels_unique(
            &[
                "housing.top.rim.inset",
                "housing_enclosure.top_flange.rim.inset",
                "base.pocket.rim",
                "very_long_single_identifier_role_name",
            ],
            16,
        );
        assert_eq!(shortened[2], "base.pocket.rim");
        assert!(shortened.iter().all(|s| s.chars().count() <= 16));
        let unique: BTreeSet<&String> = shortened.iter().collect();
        assert_eq!(unique.len(), shortened.len());

        let mesh = make_box([2.0, 2.0, 2.0]);
        let (triangulation, corner_normals) =
            mesh_model::shading::triangulate_with_corner_normals(&mesh).expect("triangulate");
        let role_labels = vec![
            RoleLabel {
                name: "housing.top.rim.inset".into(),
                position: [-0.8, -0.5, 0.9],
            },
            RoleLabel {
                name: "housing.mid.pocket.rim".into(),
                position: [-0.75, -0.45, 0.6],
            },
            RoleLabel {
                name: "housing.bot.flange.lip".into(),
                position: [-0.7, -0.4, -0.6],
            },
            RoleLabel {
                name: "right_wall.outer.cap".into(),
                position: [0.8, 0.3, 0.85],
            },
            RoleLabel {
                name: "right_wall.boss.bore".into(),
                position: [0.85, 0.25, 0.55],
            },
            RoleLabel {
                name: "right_wall.base.foot".into(),
                position: [0.75, 0.2, -0.7],
            },
        ];

        let vp = Viewport {
            x0: 0,
            y0: 0,
            w: 420,
            h: 420,
        };
        let mut fb = Framebuffer::new(vp.w, vp.h);
        let gutter = label_gutter_px(vp, true);
        let empty_pbr = PreparedPbrTable::empty();
        let proj = rasterize_tile(
            &mut fb,
            &mesh,
            &triangulation,
            &corner_normals,
            CameraView::ThreeQuarter,
            vp,
            true,
            ShadingMode::Clay,
            &EMPTY_MATERIALS,
            &empty_pbr,
            1.28,
            true,
            true,
            false,
            None,
            gutter,
        )
        .expect("projection");

        let mut occupied = Vec::new();
        let (bw, bh) = fb.draw_badge(
            8,
            8,
            "3/4",
            [245, 248, 252],
            [15, 20, 28],
            210,
            Some([96, 114, 140]),
            2,
        );
        occupied.push([6, 6, bw + 4, bh + 4]);
        occupied.push(draw_axis_triad(
            &mut fb,
            view_basis(CameraView::ThreeQuarter),
            vp,
        ));

        let placed = draw_role_callouts(&mut fb, &proj, vp, &role_labels, &mut occupied);
        assert_eq!(
            placed.len(),
            role_labels.len(),
            "all 6 margin-routed callouts should fit cleanly"
        );
        for i in 0..placed.len() {
            for j in (i + 1)..placed.len() {
                assert!(
                    !rects_overlap(placed[i], placed[j]),
                    "callout rects {i} ({:?}) and {j} ({:?}) overlap",
                    placed[i],
                    placed[j]
                );
            }
        }

        // Also verify full render_png path with labels: true produces valid PNG.
        let out = render_png(
            &mesh,
            &RenderOptions {
                size: 420,
                labels: true,
                role_labels: &role_labels,
                ..Default::default()
            },
        )
        .expect("render with margin callouts");
        assert_eq!(&out.png_bytes[0..8], b"\x89PNG\r\n\x1a\n");
    }

    #[test]
    fn margin_callouts_deduplicate_coincident_anchors_and_preserve_unique_names() {
        // 1. Prefix-preserving unique shortening prevents duplicate "..cap" pills.
        let pair = shorten_role_labels_unique(
            &["top_chamfer_extrude.cap", "pocket_recess_extrude.cap"],
            16,
        );
        assert_eq!(pair.len(), 2);
        assert_ne!(
            pair[0], pair[1],
            "distinct roles sharing .cap suffix must produce distinct display labels"
        );
        assert!(pair[0].chars().count() <= 16);
        assert!(pair[1].chars().count() <= 16);
        assert!(pair[0].starts_with("top"));
        assert!(pair[0].ends_with("..cap"));
        assert!(pair[1].starts_with("pocket"));
        assert!(pair[1].ends_with("..cap"));

        // 2. Colliding long prefixes + suffixes and exact duplicates also stay strictly unique.
        let collisions = shorten_role_labels_unique(
            &[
                "adapter_flange_upper_extrude.cap",
                "adapter_flange_lower_extrude.cap",
                "adapter_flange_lower_extrude.cap",
            ],
            16,
        );
        assert!(collisions.iter().all(|s| s.chars().count() <= 16));
        let unique_collisions: BTreeSet<&String> = collisions.iter().collect();
        assert_eq!(
            unique_collisions.len(),
            collisions.len(),
            "all shortened pills must be unique, got {collisions:?}"
        );

        // 3. Coincident screen anchors collapse cleanly, preferring short user selections / latest steps.
        let deduped_with_user = deduplicate_projected_callouts(
            vec![
                ProjectedCallout {
                    orig_idx: 0,
                    name: "step_01_extrude.cap",
                    sx: 210.0,
                    sy: 210.0,
                    z: 1.0,
                },
                ProjectedCallout {
                    orig_idx: 1,
                    name: "step_02_extrude.cap",
                    sx: 211.5,
                    sy: 210.5,
                    z: 1.0,
                },
                ProjectedCallout {
                    orig_idx: 2,
                    name: "top",
                    sx: 210.2,
                    sy: 209.8,
                    z: 1.0,
                },
            ],
            1e-3,
        );
        assert_eq!(deduped_with_user.len(), 1);
        assert_eq!(deduped_with_user[0].name, "top");

        let deduped_steps = deduplicate_projected_callouts(
            vec![
                ProjectedCallout {
                    orig_idx: 0,
                    name: "step_01_extrude.cap",
                    sx: 150.0,
                    sy: 150.0,
                    z: 0.5,
                },
                ProjectedCallout {
                    orig_idx: 1,
                    name: "step_02_extrude.cap",
                    sx: 152.0,
                    sy: 151.0,
                    z: 0.5,
                },
            ],
            1e-3,
        );
        assert_eq!(deduped_steps.len(), 1);
        assert_eq!(deduped_steps[0].name, "step_02_extrude.cap");

        // 4. End-to-end draw_role_callouts collapses coincident anchors on the rendered tile.
        let mesh = make_box([2.0, 2.0, 2.0]);
        let (triangulation, corner_normals) =
            mesh_model::shading::triangulate_with_corner_normals(&mesh).expect("triangulate");
        let vp = Viewport {
            x0: 0,
            y0: 0,
            w: 420,
            h: 420,
        };
        let mut fb = Framebuffer::new(vp.w, vp.h);
        let gutter = label_gutter_px(vp, true);
        let empty_pbr = PreparedPbrTable::empty();
        let proj = rasterize_tile(
            &mut fb,
            &mesh,
            &triangulation,
            &corner_normals,
            CameraView::ThreeQuarter,
            vp,
            true,
            ShadingMode::Clay,
            &EMPTY_MATERIALS,
            &empty_pbr,
            1.28,
            false,
            false,
            false,
            None,
            gutter,
        )
        .expect("projection");

        let coincident_labels = vec![
            RoleLabel {
                name: "base_extrude.cap".into(),
                position: [0.0, 0.0, 1.0],
            },
            RoleLabel {
                name: "top_chamfer_extrude.cap".into(),
                position: [0.0, 0.0, 1.0],
            },
            RoleLabel {
                name: "pocket_recess_extrude.cap".into(),
                position: [0.0, 0.0, 1.0],
            },
            RoleLabel {
                name: "side_wall.outer".into(),
                position: [1.0, 0.0, 0.0],
            },
        ];
        let mut occupied = Vec::new();
        let placed = draw_role_callouts(&mut fb, &proj, vp, &coincident_labels, &mut occupied);
        assert_eq!(
            placed.len(),
            2,
            "three coincident center roles must collapse to 1 pill + 1 distinct side pill"
        );
    }

    #[test]
    fn fast_srgb_lut_pow28_and_parallel_quad_sheet_are_exact_and_deterministic() {
        let lut = srgb_lut();
        for i in 0..=4096 {
            let v = i as f32 / 4096.0;
            let expected = {
                let c = v.clamp(0.0, 1.0);
                let srgb = if c <= 0.0031308 {
                    c * 12.92
                } else {
                    1.055 * c.powf(1.0 / 2.4) - 0.055
                };
                (srgb.clamp(0.0, 1.0) * 255.0).round() as u8
            };
            let actual = linear_to_srgb_u8_lut(v, lut);
            assert!(
                actual.abs_diff(expected) <= 1,
                "sRGB LUT mismatch at v={v}: actual={actual} expected={expected}"
            );
            assert!(
                (pow28(v) - v.powf(28.0)).abs() <= 1e-6,
                "pow28 mismatch at v={v}"
            );
        }

        let mesh = make_pocketed_box();
        let opts = RenderOptions {
            view: CameraView::QuadSheet,
            size: 256,
            wireframe: true,
            annotate: true,
            aa: true,
            ao: true,
            ..Default::default()
        };
        let out1 = render_png(&mesh, &opts).expect("quad_sheet render 1");
        let out2 = render_png(&mesh, &opts).expect("quad_sheet render 2");
        assert_eq!(&out1.png_bytes[0..8], b"\x89PNG\r\n\x1a\n");
        assert_eq!(
            out1.png_bytes, out2.png_bytes,
            "parallel quad_sheet must be deterministic"
        );
        let (w, h, _rgba) = decode_rgba(&out1.png_bytes);
        assert_eq!((w, h), (256, 256));
    }

    #[test]
    fn material_shading_samples_embedded_pbr_textures_normal_and_vertex_colors() {
        assert_eq!(
            ShadingMode::parse("vcolor").expect("parse vcolor"),
            ShadingMode::VertexColor
        );
        assert_eq!(ShadingMode::VertexColor.as_str(), "vcolor");

        let mut mesh = make_pocketed_box();
        let all_faces: Vec<mesh_model::FaceId> = mesh.faces.keys().copied().collect();
        mesh_model::game::smart_unwrap_and_pack(
            &mut mesh,
            &all_faces,
            &mesh_model::game::SmartUvOptions::default(),
        )
        .expect("unwrap UVs for PBR synthesis");

        let synth_opts = mesh_model::game::MaterialSynthOptions {
            preset: mesh_model::game::MaterialPreset::ScifiPanel,
            resolution: 64,
            ao_samples: 4,
            decals: vec![mesh_model::game::DecalSpec {
                kind: mesh_model::game::DecalKind::WarningStripe,
                position: [0.0, 0.0, 1.0],
                normal: [0.0, 0.0, 1.0],
                radius: 0.85,
                opacity: 1.0,
                color: Some([0.95, 0.78, 0.08]),
                ..Default::default()
            }],
            ..Default::default()
        };
        let maps = mesh_model::game::synthesize_pbr_material(&mesh, &synth_opts)
            .expect("synthesize 4-PNG PBR maps");
        let mut pbr_mat = mesh_model::game::export::Material::default();
        let mut embedded = BTreeMap::new();
        mesh_model::game::apply_synthesized_maps_to_material(
            &mut pbr_mat,
            "panel",
            &maps,
            &mut embedded,
        );
        let mut pbr_materials = BTreeMap::new();
        pbr_materials.insert(0u32, pbr_mat);

        let out_pbr = render_png(
            &mesh,
            &RenderOptions {
                size: 160,
                view: CameraView::ThreeQuarter,
                shading: ShadingMode::Material,
                annotate: false,
                wireframe: false,
                aa: false,
                ao: false,
                pbr_materials: &pbr_materials,
                embedded_textures: &embedded,
                ..Default::default()
            },
        )
        .expect("PBR material render");
        let out_flat = render_png(
            &mesh,
            &RenderOptions {
                size: 160,
                view: CameraView::ThreeQuarter,
                shading: ShadingMode::Material,
                annotate: false,
                wireframe: false,
                aa: false,
                ao: false,
                ..Default::default()
            },
        )
        .expect("flat material render");

        assert_ne!(
            out_pbr.png_bytes, out_flat.png_bytes,
            "PBR-textured render must differ from untextured flat material render"
        );
        let (wp, hp, rgba_pbr) = decode_rgba(&out_pbr.png_bytes);
        let (wf, hf, rgba_flat) = decode_rgba(&out_flat.png_bytes);
        assert_eq!((wp, hp), (160, 160));
        assert_eq!((wf, hf), (160, 160));
        let diff_pixels = rgba_pbr
            .as_chunks::<4>()
            .0
            .iter()
            .zip(rgba_flat.as_chunks::<4>().0.iter())
            .filter(|(a, b)| {
                let d = i32::from(a[0]).abs_diff(i32::from(b[0]))
                    + i32::from(a[1]).abs_diff(i32::from(b[1]))
                    + i32::from(a[2]).abs_diff(i32::from(b[2]));
                d >= 18
            })
            .count();
        assert!(
            diff_pixels > 500,
            "expected substantial pixel differences from PBR maps + decals, got {diff_pixels}"
        );

        // Verify ShadingMode::VertexColor renders neutral fallback without COLOR_0
        // and distinct non-uniform colors after baking COLOR_0.
        let out_vcol_fallback = render_png(
            &mesh,
            &RenderOptions {
                size: 128,
                shading: ShadingMode::VertexColor,
                annotate: false,
                aa: false,
                ao: false,
                ..Default::default()
            },
        )
        .expect("vcolor fallback render");
        assert_eq!(&out_vcol_fallback.png_bytes[0..8], b"\x89PNG\r\n\x1a\n");

        let vcol_report = mesh_model::vcolor::bake_vertex_colors(
            &mesh,
            &mesh_model::vcolor::VertexColorOptions {
                mode: mesh_model::vcolor::VertexColorMode::TerrainSplat,
                ..Default::default()
            },
        )
        .expect("bake COLOR_0");
        let out_vcol = render_png(
            &vcol_report.mesh,
            &RenderOptions {
                size: 160,
                view: CameraView::ThreeQuarter,
                shading: ShadingMode::VertexColor,
                annotate: false,
                aa: false,
                ao: false,
                ..Default::default()
            },
        )
        .expect("vcolor render");
        let (wv, hv, rgba_vcol) = decode_rgba(&out_vcol.png_bytes);
        assert_eq!((wv, hv), (160, 160));
        let bg = Framebuffer::new(160, 160);
        let mut distinct_fg_rgb = BTreeSet::new();
        for (px, bg_px) in rgba_vcol
            .as_chunks::<4>()
            .0
            .iter()
            .zip(bg.rgba.as_chunks::<4>().0.iter())
        {
            if px != bg_px {
                distinct_fg_rgb.insert([px[0], px[1], px[2]]);
            }
        }
        assert!(
            distinct_fg_rgb.len() > 16,
            "expected non-uniform COLOR_0 vertex colors in vcolor mode, got only {} distinct RGBs",
            distinct_fg_rgb.len()
        );
    }

    #[test]
    fn material_shading_discards_alpha_mask_cutout_pixels() {
        let foliage =
            mesh_model::game::build_foliage_cards(&mesh_model::game::FoliageCardOptions {
                kind: mesh_model::game::FoliageCardKind::FernCluster,
                card_count: 1,
                width: 1.0,
                height: 1.2,
                arch: 0.1,
                texture_resolution: 64,
                seed: 7,
                base_color: None,
            })
            .expect("build foliage cards");

        let mut pbr_mask = BTreeMap::new();
        pbr_mask.insert(0u32, foliage.material.clone());

        let mut opaque_mat = foliage.material.clone();
        opaque_mat.alpha_mode = Some(mesh_model::game::export::AlphaMode::Opaque);
        let mut pbr_opaque = BTreeMap::new();
        pbr_opaque.insert(0u32, opaque_mat);

        let out_mask = render_png(
            &foliage.mesh,
            &RenderOptions {
                size: 160,
                view: CameraView::Front,
                shading: ShadingMode::Material,
                annotate: false,
                wireframe: false,
                aa: false,
                ao: false,
                pbr_materials: &pbr_mask,
                embedded_textures: &foliage.embedded_textures,
                ..Default::default()
            },
        )
        .expect("alpha-mask foliage render");
        let out_opaque = render_png(
            &foliage.mesh,
            &RenderOptions {
                size: 160,
                view: CameraView::Front,
                shading: ShadingMode::Material,
                annotate: false,
                wireframe: false,
                aa: false,
                ao: false,
                pbr_materials: &pbr_opaque,
                embedded_textures: &foliage.embedded_textures,
                ..Default::default()
            },
        )
        .expect("opaque foliage card render");

        let (_, _, rgba_mask) = decode_rgba(&out_mask.png_bytes);
        let (_, _, rgba_opaque) = decode_rgba(&out_opaque.png_bytes);
        let bg = Framebuffer::new(160, 160);

        let mut mask_fg = 0usize;
        let mut opaque_fg = 0usize;
        let mut cutout_bg_inside_card = 0usize;
        for ((m, o), b) in rgba_mask
            .as_chunks::<4>()
            .0
            .iter()
            .zip(rgba_opaque.as_chunks::<4>().0.iter())
            .zip(bg.rgba.as_chunks::<4>().0.iter())
        {
            let m_is_fg = m != b;
            let o_is_fg = o != b;
            if m_is_fg {
                mask_fg += 1;
            }
            if o_is_fg {
                opaque_fg += 1;
            }
            if o_is_fg && !m_is_fg {
                cutout_bg_inside_card += 1;
            }
        }
        assert!(
            mask_fg > 100,
            "expected visible opaque fern leaf pixels, got mask_fg={mask_fg}"
        );
        assert!(
            opaque_fg > mask_fg + 100,
            "expected alpha cutout to discard transparent card area: opaque_fg={opaque_fg}, mask_fg={mask_fg}"
        );
        assert!(
            cutout_bg_inside_card > 100,
            "expected studio background pixels visible inside card silhouette, got {cutout_bg_inside_card}"
        );
    }

    #[test]
    fn character_turnaround_renders_valid_four_panel_png_with_head_closeup() {
        assert_eq!(
            CameraView::parse("character_turnaround").expect("parse character_turnaround"),
            CameraView::CharacterTurnaround
        );
        assert_eq!(
            CameraView::CharacterTurnaround.as_str(),
            "character_turnaround"
        );
        assert_eq!(CameraView::CharacterTurnaround.badge_label(), "TURNAROUND");

        // Build a tall humanoid-proportioned figure (torso + shoulders + distinct head block)
        // with distinct materials: slot 0 = cool blue lower body, slot 1 = warm red head/upper cap.
        let mut body = make_box([0.55, 0.32, 1.35]);
        let top_faces = mesh_model::select_normal(&body, [0.0, 0.0, 1.0], 0.99).expect("top face");
        let inset_plan = mesh_model::plan(
            &body,
            &Operation::Inset {
                face: top_faces[0],
                distance: 0.08,
            },
        )
        .expect("head neck inset");
        body = mesh_model::evaluate_reference(&inset_plan).expect("inset mesh");
        let cap_face = inset_plan.output_roles["cap"][0];
        let ext_plan = mesh_model::plan(
            &body,
            &Operation::Extrude {
                faces: vec![cap_face],
                offset: [0.0, 0.0, 0.45],
            },
        )
        .expect("head extrude");
        let mut mesh = mesh_model::evaluate_reference(&ext_plan).expect("character mesh");

        // Shift so feet rest at Z = 0.0 and tag head faces (z >= 0.72 * total height) with material 1.
        let (lo, hi) = mesh_bounds(&mesh).expect("character bounds");
        for pos in mesh.vertices.values_mut() {
            pos[2] -= lo[2];
        }
        let total_h = hi[2] - lo[2];
        let head_z_thresh = total_h * 0.72;
        for face in mesh.faces.values_mut() {
            let avg_z = face
                .vertices
                .iter()
                .filter_map(|v| mesh.vertices.get(v))
                .map(|p| p[2])
                .sum::<f32>()
                / (face.vertices.len().max(1) as f32);
            face.material = if avg_z >= head_z_thresh { 1 } else { 0 };
        }

        let mut materials = BTreeMap::new();
        materials.insert(
            0u32,
            RenderMaterial {
                base_color: Some([0.14, 0.36, 0.88]),
                metallic: Some(0.0),
                roughness: Some(0.75),
            },
        );
        materials.insert(
            1u32,
            RenderMaterial {
                base_color: Some([0.92, 0.22, 0.14]),
                metallic: Some(0.0),
                roughness: Some(0.65),
            },
        );

        let opts = RenderOptions {
            view: CameraView::CharacterTurnaround,
            size: 256,
            wireframe: false,
            annotate: true,
            shading: ShadingMode::Material,
            materials: &materials,
            aa: true,
            ao: true,
            ..Default::default()
        };

        let out1 = render_character_turnaround_png(&mesh, &opts).expect("turnaround render 1");
        let out2 = render_png(&mesh, &opts).expect("turnaround render 2 via render_png");
        assert_eq!(&out1.png_bytes[0..8], b"\x89PNG\r\n\x1a\n");
        assert_eq!(out1.view, "character_turnaround");
        assert_eq!((out1.width, out1.height), (256, 256));
        assert_eq!(
            out1.png_bytes, out2.png_bytes,
            "character_turnaround must be bit-exact deterministic across parallel runs"
        );

        let (w, h, rgba) = decode_rgba(&out1.png_bytes);
        assert_eq!((w, h), (256, 256));
        let half = 128usize;

        // Verify central divider lines are drawn crisply.
        let vdiv_idx = (64 * 256 + half) * 4;
        assert_eq!(&rgba[vdiv_idx..vdiv_idx + 4], &[74, 84, 102, 255]);
        let hdiv_idx = (half * 256 + 64) * 4;
        assert_eq!(&rgba[hdiv_idx..hdiv_idx + 4], &[74, 84, 102, 255]);

        // Count warm red (head material 1) and cool blue (body material 0) pixels per quadrant.
        let count_quad = |x0: usize, y0: usize| -> (usize, usize) {
            let mut red = 0usize;
            let mut blue = 0usize;
            for y in (y0 + 22)..(y0 + half - 4) {
                for x in (x0 + 4)..(x0 + half - 4) {
                    let idx = (y * 256 + x) * 4;
                    let r = i32::from(rgba[idx]);
                    let g = i32::from(rgba[idx + 1]);
                    let b = i32::from(rgba[idx + 2]);
                    if r >= 130 && r - b >= 45 && r - g >= 35 {
                        red += 1;
                    }
                    if b >= 120 && b - r >= 45 {
                        blue += 1;
                    }
                }
            }
            (red, blue)
        };

        let (front_red, front_blue) = count_quad(0, 0);
        let (side_red, side_blue) = count_quad(half, 0);
        let (back_red, back_blue) = count_quad(0, half);
        let (head_red, _head_blue) = count_quad(half, half);

        assert!(
            front_red > 20 && front_blue > 100,
            "FRONT panel must show both head and body: red={front_red}, blue={front_blue}"
        );
        assert!(
            side_red > 20 && side_blue > 80,
            "SIDE panel must show both head and body: red={side_red}, blue={side_blue}"
        );
        assert!(
            back_red > 20 && back_blue > 100,
            "BACK panel must show both head and body: red={back_red}, blue={back_blue}"
        );
        assert!(
            head_red > front_red * 2,
            "3/4 HEAD closeup must frame the upper ~38% much larger than full-body FRONT: head_red={head_red}, front_red={front_red}"
        );
    }

    #[test]
    fn expression_sheet_and_pose_sheet_render_valid_distinct_four_panel_pngs() {
        use mesh_model::character_skin::{
            AnimationPreset, AutoSkinOptions, MorphDelta, MorphTarget, RigPreset, auto_bind,
            preset_bones, procedural_clip,
        };

        assert_eq!(
            CameraView::parse("expression_sheet").expect("parse expression_sheet"),
            CameraView::ExpressionSheet
        );
        assert_eq!(CameraView::ExpressionSheet.as_str(), "expression_sheet");
        assert_eq!(CameraView::ExpressionSheet.badge_label(), "EXPRESSIONS");
        assert_eq!(
            CameraView::parse("pose_sheet").expect("parse pose_sheet"),
            CameraView::PoseSheet
        );
        assert_eq!(CameraView::PoseSheet.as_str(), "pose_sheet");
        assert_eq!(CameraView::PoseSheet.badge_label(), "POSES");

        // Build a subdivided humanoid-proportioned character mesh resting on Z = 0..1.8.
        let base = make_box([0.65, 0.36, 1.8]);
        let all_faces = base.faces.keys().copied().collect();
        let mut mesh = mesh_model::evaluate_reference(
            &mesh_model::plan(
                &base,
                &Operation::SubdivideFaces {
                    faces: all_faces,
                    segments: 4,
                },
            )
            .expect("subdivide"),
        )
        .expect("subdivided character");
        let (lo, _) = mesh_bounds(&mesh).expect("bounds");
        for p in mesh.vertices.values_mut() {
            p[2] -= lo[2];
        }

        let bones = preset_bones(&mesh, RigPreset::Biped, None).expect("biped bones");
        let mut skin = auto_bind(&mesh, 1, bones, &AutoSkinOptions::default())
            .expect("auto_bind")
            .definition;

        // Add 3 pronounced facial morphs on upper-head vertices (top 22%, Z >= 1.35) so pixel diffs are unmistakable.
        let mut smile_deltas = Vec::new();
        let mut snarl_deltas = Vec::new();
        let mut shock_deltas = Vec::new();
        for (ord, pos) in mesh.vertices.values().enumerate() {
            if pos[2] >= 1.35 {
                let sign_x = if pos[0] >= 0.0 { 1.0 } else { -1.0 };
                smile_deltas.push(MorphDelta {
                    vertex: ord as u32,
                    offset: [0.06 * sign_x, -0.08, 0.04],
                });
                snarl_deltas.push(MorphDelta {
                    vertex: ord as u32,
                    offset: [-0.04 * sign_x, -0.10, -0.05],
                });
                shock_deltas.push(MorphDelta {
                    vertex: ord as u32,
                    offset: [0.0, -0.09, 0.10],
                });
            }
        }
        assert!(!smile_deltas.is_empty());
        skin.morph_targets.push(MorphTarget {
            name: "smile".into(),
            deltas: smile_deltas,
        });
        skin.morph_targets.push(MorphTarget {
            name: "snarl".into(),
            deltas: snarl_deltas,
        });
        skin.morph_targets.push(MorphTarget {
            name: "shock".into(),
            deltas: shock_deltas,
        });

        let walk = procedural_clip(
            &skin,
            AnimationPreset::WalkCycle,
            1.0,
            1.0,
            Some("walk_cycle"),
        )
        .expect("walk_cycle");
        skin.clips.push(walk);

        // Helper comparing interior pixels (excluding top badge row) of two 128x128 quadrants.
        let quad_diff_pixels =
            |rgba: &[u8], size: usize, a: (usize, usize), b: (usize, usize)| -> usize {
                let half = size / 2;
                let mut diff = 0usize;
                for dy in 22..(half - 4) {
                    for dx in 4..(half - 4) {
                        let ia = ((a.1 + dy) * size + (a.0 + dx)) * 4;
                        let ib = ((b.1 + dy) * size + (b.0 + dx)) * 4;
                        let delta = i32::from(rgba[ia]).abs_diff(i32::from(rgba[ib]))
                            + i32::from(rgba[ia + 1]).abs_diff(i32::from(rgba[ib + 1]))
                            + i32::from(rgba[ia + 2]).abs_diff(i32::from(rgba[ib + 2]));
                        if delta >= 12 {
                            diff += 1;
                        }
                    }
                }
                diff
            };

        // 1. Expression sheet: valid 256x256 PNG, deterministic, morphed panels visibly differ from NEUTRAL.
        let expr_opts = RenderOptions {
            view: CameraView::ExpressionSheet,
            size: 256,
            annotate: true,
            aa: false,
            ao: true,
            ..Default::default()
        };
        let expr1 = render_expression_sheet_png(&mesh, &skin, None, &expr_opts)
            .expect("expression_sheet 1");
        let expr2 = render_expression_sheet_png(&mesh, &skin, None, &expr_opts)
            .expect("expression_sheet 2");
        assert_eq!(&expr1.png_bytes[0..8], b"\x89PNG\r\n\x1a\n");
        assert_eq!(expr1.view, "expression_sheet");
        assert_eq!((expr1.width, expr1.height), (256, 256));
        assert_eq!(expr1.png_bytes, expr2.png_bytes);
        let (ew, eh, expr_rgba) = decode_rgba(&expr1.png_bytes);
        assert_eq!((ew, eh), (256, 256));

        let diff_smile = quad_diff_pixels(&expr_rgba, 256, (0, 0), (128, 0));
        let diff_snarl = quad_diff_pixels(&expr_rgba, 256, (0, 0), (0, 128));
        let diff_shock = quad_diff_pixels(&expr_rgba, 256, (0, 0), (128, 128));
        assert!(
            diff_smile > 50,
            "SMILE panel must visibly differ from NEUTRAL: diff={diff_smile}"
        );
        assert!(
            diff_snarl > 50,
            "SNARL panel must visibly differ from NEUTRAL: diff={diff_snarl}"
        );
        assert!(
            diff_shock > 50,
            "SHOCK panel must visibly differ from NEUTRAL: diff={diff_shock}"
        );

        // 2. Pose sheet: valid 256x256 PNG, deterministic, animated walk_cycle panels visibly differ from BIND.
        let pose_opts = RenderOptions {
            view: CameraView::PoseSheet,
            size: 256,
            annotate: true,
            aa: false,
            ao: true,
            ..Default::default()
        };
        let pose1 = render_pose_sheet_png(&mesh, &skin, Some("walk_cycle"), &pose_opts)
            .expect("pose_sheet 1");
        let pose2 = render_pose_sheet_png(&mesh, &skin, None, &pose_opts).expect("pose_sheet 2");
        assert_eq!(&pose1.png_bytes[0..8], b"\x89PNG\r\n\x1a\n");
        assert_eq!(pose1.view, "pose_sheet");
        assert_eq!((pose1.width, pose1.height), (256, 256));
        assert_eq!(pose1.png_bytes, pose2.png_bytes);
        let (pw, ph, pose_rgba) = decode_rgba(&pose1.png_bytes);
        assert_eq!((pw, ph), (256, 256));

        let diff_25 = quad_diff_pixels(&pose_rgba, 256, (0, 0), (128, 0));
        let diff_50 = quad_diff_pixels(&pose_rgba, 256, (0, 0), (0, 128));
        let diff_75 = quad_diff_pixels(&pose_rgba, 256, (0, 0), (128, 128));
        assert!(
            diff_25.max(diff_50).max(diff_75) > 50,
            "walk_cycle panels must visibly differ from BIND: diff_25={diff_25}, diff_50={diff_50}, diff_75={diff_75}"
        );

        // 3. render_png rejects expression_sheet/pose_sheet without skin cleanly.
        assert!(render_png(&mesh, &expr_opts).is_err());
        assert!(render_png(&mesh, &pose_opts).is_err());
    }

    #[test]
    fn character_turnaround_and_expression_sheet_face_plus_y_front() {
        use mesh_model::character_skin::{AutoSkinOptions, RigPreset, auto_bind, preset_bones};

        // Humanoid box resting on Z = 0..1.8 with +Y (character front) painted bright green
        // and -Y (character back) painted bright red.
        let mut mesh = make_box([0.55, 0.36, 1.8]);
        let (lo, _) = mesh_bounds(&mesh).expect("bounds");
        for p in mesh.vertices.values_mut() {
            p[2] -= lo[2];
        }
        let front_faces =
            mesh_model::select_normal(&mesh, [0.0, 1.0, 0.0], 0.99).expect("+Y front faces");
        let back_faces =
            mesh_model::select_normal(&mesh, [0.0, -1.0, 0.0], 0.99).expect("-Y back faces");
        for fid in front_faces {
            mesh.faces.get_mut(&fid).unwrap().material = 1;
        }
        for fid in back_faces {
            mesh.faces.get_mut(&fid).unwrap().material = 2;
        }

        let mut materials = BTreeMap::new();
        materials.insert(
            0u32,
            RenderMaterial {
                base_color: Some([0.45, 0.45, 0.48]),
                metallic: Some(0.0),
                roughness: Some(0.75),
            },
        );
        materials.insert(
            1u32,
            RenderMaterial {
                base_color: Some([0.10, 0.88, 0.16]),
                metallic: Some(0.0),
                roughness: Some(0.65),
            },
        );
        materials.insert(
            2u32,
            RenderMaterial {
                base_color: Some([0.90, 0.12, 0.10]),
                metallic: Some(0.0),
                roughness: Some(0.65),
            },
        );

        let count_green_red = |rgba: &[u8], size: usize, x0: usize, y0: usize| -> (usize, usize) {
            let half = size / 2;
            let mut green = 0usize;
            let mut red = 0usize;
            for y in (y0 + 22)..(y0 + half - 4) {
                for x in (x0 + 4)..(x0 + half - 4) {
                    let idx = (y * size + x) * 4;
                    let r = i32::from(rgba[idx]);
                    let g = i32::from(rgba[idx + 1]);
                    let b = i32::from(rgba[idx + 2]);
                    if g >= 130 && g - r >= 45 && g - b >= 45 {
                        green += 1;
                    }
                    if r >= 130 && r - g >= 45 && r - b >= 45 {
                        red += 1;
                    }
                }
            }
            (green, red)
        };

        let turn_opts = RenderOptions {
            view: CameraView::CharacterTurnaround,
            size: 256,
            annotate: false,
            shading: ShadingMode::Material,
            materials: &materials,
            aa: false,
            ao: false,
            ..Default::default()
        };
        let turn = render_character_turnaround_png(&mesh, &turn_opts).expect("turnaround render");
        let (_, _, turn_rgba) = decode_rgba(&turn.png_bytes);
        let (front_g, front_r) = count_green_red(&turn_rgba, 256, 0, 0);
        let (back_g, back_r) = count_green_red(&turn_rgba, 256, 0, 128);
        let (head_g, head_r) = count_green_red(&turn_rgba, 256, 128, 128);
        assert!(
            front_g > 200 && front_r == 0,
            "FRONT turnaround panel must view +Y front face (green): green={front_g}, red={front_r}"
        );
        assert!(
            back_r > 200 && back_g == 0,
            "BACK turnaround panel must view -Y back face (red): green={back_g}, red={back_r}"
        );
        assert!(
            head_g > 100 && head_r == 0,
            "3/4 HEAD turnaround panel must view +Y front face (green): green={head_g}, red={head_r}"
        );

        let bones = preset_bones(&mesh, RigPreset::Biped, None).expect("biped bones");
        let skin = auto_bind(&mesh, 1, bones, &AutoSkinOptions::default())
            .expect("auto_bind")
            .definition;
        let expr_opts = RenderOptions {
            view: CameraView::ExpressionSheet,
            size: 256,
            annotate: false,
            shading: ShadingMode::Material,
            materials: &materials,
            aa: false,
            ao: false,
            ..Default::default()
        };
        let expr = render_expression_sheet_png(&mesh, &skin, None, &expr_opts)
            .expect("expression_sheet render");
        let (_, _, expr_rgba) = decode_rgba(&expr.png_bytes);
        let (neutral_g, neutral_r) = count_green_red(&expr_rgba, 256, 0, 0);
        let (alt_front_g, alt_front_r) = count_green_red(&expr_rgba, 256, 128, 128);
        assert!(
            neutral_g > 100 && neutral_r == 0,
            "expression_sheet NEUTRAL panel must view +Y front face (green): green={neutral_g}, red={neutral_r}"
        );
        assert!(
            alt_front_g > 100 && alt_front_r == 0,
            "expression_sheet fallback FRONT panel must view +Y front face (green): green={alt_front_g}, red={alt_front_r}"
        );
    }
}
