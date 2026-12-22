//! Unified multi-part skinned character composer (`compose_skinned_character`).
//!
//! Combines a rigged base character body and multiple skinned or rigidly-attached
//! garments, armor, weapons, and alpha-card hair into one multi-material skinned
//! character sharing a single skeleton, unified animation clips, dense morph targets,
//! optional opaque PBR texture atlasing (collapsing opaque parts into 1 draw call
//! while keeping `AlphaMode::Mask` hair slots separate), and both GLB 2.0 and
//! `MOLDPAK1` (`PackAsset`) outputs.

use super::export::{AlphaMode, EmbeddedTextures, Material, TextureReference};
use super::*;
use crate::character_skin::{self, Binding, Definition, Influence, MAX_INFLUENCES, MorphTarget};
use crate::moldpack::{
    PackAsset, PackBone, PackMesh, PackMorphTarget, PackRagdollCapsule, PackSkin, PackSocket,
    PackSubMesh, PackTexture,
};
use serde_json::{Value, json};
use std::io::Cursor;

/// One input part (base body or attachment) for [`compose_skinned_character`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CharacterPartInput {
    pub name: String,
    pub mesh: PolyMesh,
    /// Optional skinning definition whose bone names match bones on the base body skeleton.
    /// When `None`, `rigid_bone_name` must be `Some(...)` to bind every vertex 100% rigidly.
    pub skin: Option<Definition>,
    /// Base skeleton bone name for 100% rigid binding when `skin` is `None`.
    pub rigid_bone_name: Option<String>,
    /// PBR materials keyed by this part's local face `material` slot ID.
    pub materials: BTreeMap<u32, Material>,
    /// Embedded PNG textures referenced by `materials`.
    pub embedded_textures: EmbeddedTextures,
    /// Allow open / self-intersecting cards (e.g. `AlphaCards` hair ribbons).
    pub allow_self_intersections: bool,
}

/// Configuration for [`compose_skinned_character`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ComposeCharacterOptions {
    pub name: String,
    /// When `true` and `>= 2` opaque material slots exist (with at least one textured opaque part),
    /// pack all opaque parts into a single 4-map PBR atlas slot (`1` opaque draw call) while
    /// keeping `AlphaMode::Mask` / double-sided slots separate.
    pub atlas_opaque_materials: bool,
    /// Square resolution of the packed opaque PBR atlas (`128..=2048`, default `512`).
    pub atlas_resolution: u32,
    /// Auto-fit rest-space ragdoll/hitbox capsules from `body` into `pack_asset.skin`.
    pub include_ragdoll: bool,
    /// Attachment sockets to store inside `pack_asset.skin.sockets`.
    pub sockets: Vec<PackSocket>,
}

impl Default for ComposeCharacterOptions {
    fn default() -> Self {
        Self {
            name: "composed_character".into(),
            atlas_opaque_materials: true,
            atlas_resolution: 512,
            include_ragdoll: true,
            sockets: Vec::new(),
        }
    }
}

/// Composed multi-part skinned character, unified GLB 2.0 binary, and `MOLDPAK1` asset.
#[derive(Clone, Debug, PartialEq)]
pub struct ComposedCharacterResult {
    pub name: String,
    pub mesh: PolyMesh,
    pub skin: Definition,
    pub materials: BTreeMap<u32, Material>,
    pub embedded_textures: EmbeddedTextures,
    pub part_count: usize,
    pub total_vertices: usize,
    pub total_triangles: usize,
    pub draw_calls: usize,
    pub opaque_slots: usize,
    pub alpha_mask_slots: usize,
    pub allow_self_intersections: bool,
    pub glb_bytes: Vec<u8>,
    pub pack_asset: PackAsset,
}

// ============================================================================
// Internal Helpers: FNV-1a64, Quaternion, Color Conversion, PNG Decode/Encode
// ============================================================================

struct Fnv1a64(u64);

impl Fnv1a64 {
    #[inline]
    fn new() -> Self {
        Self(0xcbf2_9ce4_8422_2325)
    }

    #[inline]
    fn write_bytes(&mut self, bytes: &[u8]) {
        let mut h = self.0;
        for &b in bytes {
            h = (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3);
        }
        self.0 = h;
    }

    fn finish(self) -> String {
        format!("fnv1a64:{:016x}", self.0)
    }
}

impl std::io::Write for Fnv1a64 {
    #[inline]
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.write_bytes(buf);
        Ok(buf.len())
    }

    #[inline]
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn compute_binding_from_triangulation(
    mesh: &PolyMesh,
    revision: u64,
    t: &Triangulation,
) -> Result<Binding, ModelError> {
    let mut topo = Fnv1a64::new();
    for v in mesh.vertices.keys() {
        topo.write_bytes(&v.0.to_le_bytes());
    }
    for (id, f) in &mesh.faces {
        topo.write_bytes(&id.0.to_le_bytes());
        topo.write_bytes(&(f.vertices.len() as u64).to_le_bytes());
        for v in &f.vertices {
            topo.write_bytes(&v.0.to_le_bytes());
        }
        topo.write_bytes(&(f.hole_starts.len() as u64).to_le_bytes());
        for s in &f.hole_starts {
            topo.write_bytes(&s.to_le_bytes());
        }
    }
    for tri in &t.mesh.triangles {
        for v in tri {
            topo.write_bytes(&v.to_le_bytes());
        }
    }
    let topology_fingerprint = topo.finish();
    Ok(Binding {
        source_revision: revision,
        vertex_count: mesh.vertices.len(),
        topology_fingerprint,
        rest_fingerprint: crate::character_skin::rest_content_fingerprint(mesh),
    })
}

fn sanitize_prefix(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut prev_us = false;
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
            out.push(ch.to_ascii_lowercase());
            prev_us = false;
        } else if !prev_us && !out.is_empty() {
            out.push('_');
            prev_us = true;
        }
    }
    while out.ends_with('_') {
        out.pop();
    }
    if out.is_empty() {
        "composed_character".to_owned()
    } else {
        out
    }
}

fn frame_quaternion(frame: &crate::assembly::Frame) -> [f32; 4] {
    let r = frame.rotation.map(|row| row.map(f64::from));
    let trace = r[0][0] + r[1][1] + r[2][2];
    let q = if trace > 0.0 {
        let s = (trace + 1.0).sqrt() * 2.0;
        [
            (r[2][1] - r[1][2]) / s,
            (r[0][2] - r[2][0]) / s,
            (r[1][0] - r[0][1]) / s,
            0.25 * s,
        ]
    } else if r[0][0] > r[1][1] && r[0][0] > r[2][2] {
        let s = (1.0 + r[0][0] - r[1][1] - r[2][2]).max(0.0).sqrt() * 2.0;
        [
            0.25 * s,
            (r[0][1] + r[1][0]) / s,
            (r[0][2] + r[2][0]) / s,
            (r[2][1] - r[1][2]) / s,
        ]
    } else if r[1][1] > r[2][2] {
        let s = (1.0 + r[1][1] - r[0][0] - r[2][2]).max(0.0).sqrt() * 2.0;
        [
            (r[0][1] + r[1][0]) / s,
            0.25 * s,
            (r[1][2] + r[2][1]) / s,
            (r[0][2] - r[2][0]) / s,
        ]
    } else {
        let s = (1.0 + r[2][2] - r[0][0] - r[1][1]).max(0.0).sqrt() * 2.0;
        [
            (r[0][2] + r[2][0]) / s,
            (r[1][2] + r[2][1]) / s,
            0.25 * s,
            (r[1][0] - r[0][1]) / s,
        ]
    };
    let len = q.iter().map(|x| x * x).sum::<f64>().sqrt();
    if len > 1e-15 && len.is_finite() {
        q.map(|x| (x / len) as f32)
    } else {
        [0.0, 0.0, 0.0, 1.0]
    }
}

#[inline]
fn srgb_to_linear(u: f64) -> f64 {
    if u <= 0.04045 {
        u / 12.92
    } else {
        ((u + 0.055) / 1.055).powf(2.4)
    }
}

#[inline]
fn linear_to_srgb_u8(x: f64) -> u8 {
    let c = x.clamp(0.0, 1.0);
    let s = if c <= 0.0031308 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    };
    (s * 255.0).round().clamp(0.0, 255.0) as u8
}

#[inline]
fn linear_to_u8(x: f64) -> u8 {
    (x.clamp(0.0, 1.0) * 255.0).round().clamp(0.0, 255.0) as u8
}

const U8_TO_F64: [f64; 256] = {
    let mut t = [0.0_f64; 256];
    let mut i = 0usize;
    while i < 256 {
        t[i] = (i as f64) / 255.0;
        i += 1;
    }
    t
};

struct DecodedRgba {
    width: usize,
    height: usize,
    pixels: Vec<u8>,
}

impl DecodedRgba {
    #[inline]
    fn precompute_x_samples(&self, inner_px: usize) -> Vec<(usize, usize, f64)> {
        let w = self.width as f64;
        let max_x = (w - 1.0).max(0.0);
        let max_xi = self.width - 1;
        let inner_f = inner_px as f64;
        let mut xs = Vec::with_capacity(inner_px);
        for ix in 0..inner_px {
            let lu = (ix as f64 + 0.5) / inner_f;
            let fx = (lu.clamp(0.0, 1.0) * w - 0.5).clamp(0.0, max_x);
            let x0 = fx.floor() as usize;
            let x1 = (x0 + 1).min(max_xi);
            let tx = fx - x0 as f64;
            xs.push((x0 * 4, x1 * 4, tx));
        }
        xs
    }

    #[inline]
    fn row_sample_params(&self, lv: f64) -> (usize, usize, f64) {
        let h = self.height as f64;
        let fy = (lv.clamp(0.0, 1.0) * h - 0.5).clamp(0.0, (h - 1.0).max(0.0));
        let y0 = fy.floor() as usize;
        let y1 = (y0 + 1).min(self.height - 1);
        let ty = fy - y0 as f64;
        (y0 * self.width * 4, y1 * self.width * 4, ty)
    }

    #[inline]
    #[allow(clippy::too_many_arguments)]
    fn sample_channel(
        &self,
        row0: usize,
        row1: usize,
        x0_4: usize,
        x1_4: usize,
        tx: f64,
        ty: f64,
        c: usize,
    ) -> f64 {
        let p00 = U8_TO_F64[self.pixels[row0 + x0_4 + c] as usize];
        let p10 = U8_TO_F64[self.pixels[row0 + x1_4 + c] as usize];
        let p01 = U8_TO_F64[self.pixels[row1 + x0_4 + c] as usize];
        let p11 = U8_TO_F64[self.pixels[row1 + x1_4 + c] as usize];
        let top = p00 + (p10 - p00) * tx;
        let bot = p01 + (p11 - p01) * tx;
        top + (bot - top) * ty
    }
}

fn decode_png_to_rgba(bytes: &[u8]) -> Result<DecodedRgba, ModelError> {
    let mut decoder = png::Decoder::new(Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder
        .read_info()
        .map_err(|e| invalid(format!("failed to decode PNG header: {e}")))?;
    let buf_size = reader
        .output_buffer_size()
        .ok_or_else(|| invalid("PNG output buffer size overflow"))?;
    let mut raw = vec![0u8; buf_size];
    let info = reader
        .next_frame(&mut raw)
        .map_err(|e| invalid(format!("failed to decode PNG frame: {e}")))?;
    raw.truncate(info.buffer_size());

    let width = info.width as usize;
    let height = info.height as usize;
    if width == 0 || height == 0 {
        return Err(invalid("PNG image has zero dimension"));
    }
    let count = width * height;
    let pixels = match info.color_type {
        png::ColorType::Rgba => {
            if raw.len() != count * 4 {
                return Err(invalid("RGBA PNG byte length mismatch"));
            }
            raw
        }
        png::ColorType::Rgb => {
            if raw.len() != count * 3 {
                return Err(invalid("RGB PNG byte length mismatch"));
            }
            let mut out = Vec::with_capacity(count * 4);
            for chunk in raw.as_chunks::<3>().0 {
                out.extend_from_slice(&[chunk[0], chunk[1], chunk[2], 255]);
            }
            out
        }
        png::ColorType::Grayscale => {
            if raw.len() != count {
                return Err(invalid("Grayscale PNG byte length mismatch"));
            }
            let mut out = Vec::with_capacity(count * 4);
            for &g in &raw {
                out.extend_from_slice(&[g, g, g, 255]);
            }
            out
        }
        png::ColorType::GrayscaleAlpha => {
            if raw.len() != count * 2 {
                return Err(invalid("GrayscaleAlpha PNG byte length mismatch"));
            }
            let mut out = Vec::with_capacity(count * 4);
            for chunk in raw.as_chunks::<2>().0 {
                out.extend_from_slice(&[chunk[0], chunk[0], chunk[0], chunk[1]]);
            }
            out
        }
        other => {
            return Err(invalid(format!(
                "unsupported decoded PNG color type: {other:?}"
            )));
        }
    };
    Ok(DecodedRgba {
        width,
        height,
        pixels,
    })
}

fn encode_rgb_png(resolution: u32, rgb: &[u8]) -> Result<Vec<u8>, ModelError> {
    let mut out = Vec::with_capacity((rgb.len() / 4).max(256));
    {
        let mut encoder = png::Encoder::new(&mut out, resolution, resolution);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder
            .write_header()
            .map_err(|e| invalid(format!("failed to write atlas PNG header: {e}")))?;
        writer
            .write_image_data(rgb)
            .map_err(|e| invalid(format!("failed to encode atlas PNG data: {e}")))?;
    }
    Ok(out)
}

#[inline]
fn effective_alpha_mode(mat: &Material) -> AlphaMode {
    if let Some(mode) = &mat.alpha_mode {
        mode.clone()
    } else if mat.base_color[3] < 1.0 {
        AlphaMode::Blend
    } else {
        AlphaMode::Opaque
    }
}

#[derive(Clone, Copy)]
struct UvTileRect {
    u_min: f32,
    v_min: f32,
    u_max: f32,
    v_max: f32,
}

impl UvTileRect {
    #[inline]
    fn remap(self, uv: [f32; 2]) -> [f32; 2] {
        let norm = |t: f32| -> f32 {
            if (-1e-4..=1.0 + 1e-4).contains(&t) {
                t.clamp(0.0, 1.0)
            } else {
                t.rem_euclid(1.0)
            }
        };
        let u = norm(uv[0]);
        let v = norm(uv[1]);
        [
            self.u_min + u * (self.u_max - self.u_min),
            self.v_min + v * (self.v_max - self.v_min),
        ]
    }
}

fn normalize_influences(
    raw: &[Influence],
    bone_count: usize,
) -> Result<Vec<Influence>, ModelError> {
    if raw.len() <= MAX_INFLUENCES {
        let mut entries = [(0u32, 0.0_f64); MAX_INFLUENCES];
        let mut len = 0usize;
        for inf in raw {
            if inf.bone as usize >= bone_count || !inf.weight.is_finite() || inf.weight < 0.0 {
                return Err(invalid(
                    "composed vertex influence has invalid bone index or weight",
                ));
            }
            let w = f64::from(inf.weight);
            if let Some(slot) = entries[..len].iter_mut().find(|(b, _)| *b == inf.bone) {
                slot.1 += w;
            } else {
                entries[len] = (inf.bone, w);
                len += 1;
            }
        }
        // Keep only positive weights and sort by ascending bone index (bit-exact with BTreeMap).
        let mut write = 0usize;
        for read in 0..len {
            if entries[read].1 > 0.0 {
                entries[write] = entries[read];
                write += 1;
            }
        }
        len = write;
        if len == 0 {
            return Err(invalid("composed vertex has zero positive skin weight"));
        }
        // Insertion sort for <= 4 elements.
        for i in 1..len {
            let key = entries[i];
            let mut j = i;
            while j > 0 && entries[j - 1].0 > key.0 {
                entries[j] = entries[j - 1];
                j -= 1;
            }
            entries[j] = key;
        }
        let mut total = 0.0_f64;
        for &(_, w) in &entries[..len] {
            total += w;
        }
        if !total.is_finite() || total <= 0.0 {
            return Err(invalid("composed vertex skin weight sum is nonpositive"));
        }
        let mut out = Vec::with_capacity(len);
        for &(bone, w) in &entries[..len] {
            out.push(Influence {
                bone,
                weight: (w / total) as f32,
            });
        }
        return Ok(out);
    }

    let mut merged: BTreeMap<u32, f64> = BTreeMap::new();
    for inf in raw {
        if inf.bone as usize >= bone_count || !inf.weight.is_finite() || inf.weight < 0.0 {
            return Err(invalid(
                "composed vertex influence has invalid bone index or weight",
            ));
        }
        *merged.entry(inf.bone).or_default() += f64::from(inf.weight);
    }
    merged.retain(|_, w| *w > 0.0);
    if merged.is_empty() {
        return Err(invalid("composed vertex has zero positive skin weight"));
    }
    // Keep top MAX_INFLUENCES deterministically if remapping exceeded 4.
    if merged.len() > MAX_INFLUENCES {
        let mut pairs: Vec<(u32, f64)> = merged.into_iter().collect();
        pairs.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        pairs.truncate(MAX_INFLUENCES);
        merged = pairs.into_iter().collect();
    }
    let total: f64 = merged.values().sum();
    if !total.is_finite() || total <= 0.0 {
        return Err(invalid("composed vertex skin weight sum is nonpositive"));
    }
    Ok(merged
        .into_iter()
        .map(|(bone, w)| Influence {
            bone,
            weight: (w / total) as f32,
        })
        .collect())
}

// ============================================================================
// Tangent Frames (MikkTSpace with Per-Corner Safe Orthogonal Fallback)
// ============================================================================

fn fallback_tangent_frame(normal: [f32; 3]) -> [f32; 4] {
    let n_raw = normal.map(f64::from);
    let n_len = dot(n_raw, n_raw).sqrt();
    let n = if n_len.is_finite() && n_len > 1e-12 {
        n_raw.map(|x| x / n_len)
    } else {
        [0.0, 0.0, 1.0]
    };
    let axis = if n[0].abs() < 0.9 {
        [1.0, 0.0, 0.0]
    } else {
        [0.0, 1.0, 0.0]
    };
    let t_raw = cross(axis, n);
    let t_len = dot(t_raw, t_raw).sqrt();
    let t = if t_len.is_finite() && t_len > 1e-12 {
        t_raw.map(|x| x / t_len)
    } else {
        [1.0, 0.0, 0.0]
    };
    [t[0] as f32, t[1] as f32, t[2] as f32, 1.0]
}

fn compute_composed_tangents(
    mesh: &PolyMesh,
    v_lookup: &crate::fast_hash::VertexLookup,
    v_positions: &[[f32; 3]],
    rest_normals: &[[[f32; 3]; 3]],
    triangles: &[(FaceId, [usize; 3], usize)],
) -> (Vec<[[f32; 4]; 3]>, bool) {
    struct Geometry<'a> {
        positions: Vec<[[f32; 3]; 3]>,
        uvs: Vec<[[f32; 2]; 3]>,
        rest_normals: &'a [[[f32; 3]; 3]],
        triangles: &'a [(FaceId, [usize; 3], usize)],
        output: Vec<[[f32; 4]; 3]>,
    }
    impl mikktspace::Geometry for Geometry<'_> {
        fn num_faces(&self) -> usize {
            self.positions.len()
        }
        fn num_vertices_of_face(&self, _: usize) -> usize {
            3
        }
        fn position(&self, f: usize, v: usize) -> [f32; 3] {
            self.positions[f][v]
        }
        fn normal(&self, f: usize, v: usize) -> [f32; 3] {
            self.rest_normals[self.triangles[f].2][v]
        }
        fn tex_coord(&self, f: usize, v: usize) -> [f32; 2] {
            self.uvs[f][v]
        }
        fn set_tangent_encoded(&mut self, t: [f32; 4], f: usize, v: usize) {
            self.output[f][v] = t;
        }
    }

    let count = triangles.len();
    let mut positions = Vec::with_capacity(count);
    let mut uvs = Vec::with_capacity(count);
    for &(fid, corners, _) in triangles {
        let f = &mesh.faces[&fid];
        positions.push(corners.map(|c| v_positions[v_lookup.get(f.vertices[c]).unwrap() as usize]));
        uvs.push(corners.map(|c| f.corner_uvs[c]));
    }
    let mut g = Geometry {
        positions,
        uvs,
        rest_normals,
        triangles,
        output: vec![[[f32::NAN; 4]; 3]; count],
    };
    let _ = mikktspace::generate_tangents(&mut g);
    let mut all_mikk = true;
    for (tri_out, &(_, _, global_ti)) in g.output.iter_mut().zip(triangles) {
        let tri_ns = &rest_normals[global_ti];
        for (frame, &normal) in tri_out.iter_mut().zip(tri_ns) {
            let n_raw = normal.map(f64::from);
            let n_len = dot(n_raw, n_raw).sqrt();
            let n = if n_len.is_finite() && n_len > 1e-12 {
                n_raw.map(|x| x / n_len)
            } else {
                [0.0, 0.0, 1.0]
            };
            let raw = [
                f64::from(frame[0]),
                f64::from(frame[1]),
                f64::from(frame[2]),
            ];
            let len = dot(raw, raw).sqrt();
            let ortho = dot(raw, n);
            let tangent_raw = std::array::from_fn(|k| raw[k] - n[k] * ortho);
            let t_len = dot(tangent_raw, tangent_raw).sqrt();
            if frame.iter().all(|v| v.is_finite())
                && len.is_finite()
                && (len - 1.0).abs() <= 1e-3
                && ortho.abs() <= 1e-3
                && [-1.0, 1.0].contains(&frame[3])
                && t_len.is_finite()
                && t_len > 1e-12
            {
                let t = tangent_raw.map(|x| (x / t_len) as f32);
                frame[0] = t[0];
                frame[1] = t[1];
                frame[2] = t[2];
            } else {
                *frame = fallback_tangent_frame(normal);
                all_mikk = false;
            }
        }
    }
    (g.output, all_mikk)
}

// ============================================================================
// Opaque PBR Atlas Packing
// ============================================================================

struct OpaqueAtlasSource<'a> {
    part_idx: usize,
    local_slot: u32,
    material: Material,
    textures: &'a EmbeddedTextures,
}

#[derive(Clone, Copy)]
struct AtlasTileGeom {
    tile_x0: usize,
    tile_y0: usize,
    inner_x0: usize,
    inner_y0: usize,
    inner_x1: usize,
    inner_y1: usize,
}

fn fill_solid_tile(buf: &mut [u8], res: usize, g: AtlasTileGeom, tile_px: usize, rgb: [u8; 3]) {
    for py in g.tile_y0..(g.tile_y0 + tile_px) {
        let start = (py * res + g.tile_x0) * 3;
        let end = start + tile_px * 3;
        for px in buf[start..end].as_chunks_mut::<3>().0 {
            *px = rgb;
        }
    }
}

fn copy_tile_gutters(buf: &mut [u8], res: usize, g: AtlasTileGeom, tile_px: usize) {
    let row_bytes = tile_px * 3;
    let first_inner_off = (g.inner_y0 * res + g.tile_x0) * 3;
    let first_row_copy: Vec<u8> = buf[first_inner_off..first_inner_off + row_bytes].to_vec();
    for py in g.tile_y0..g.inner_y0 {
        let dst = (py * res + g.tile_x0) * 3;
        buf[dst..dst + row_bytes].copy_from_slice(&first_row_copy);
    }
    let last_inner_off = ((g.inner_y1 - 1) * res + g.tile_x0) * 3;
    let last_row_copy: Vec<u8> = buf[last_inner_off..last_inner_off + row_bytes].to_vec();
    for py in g.inner_y1..(g.tile_y0 + tile_px) {
        let dst = (py * res + g.tile_x0) * 3;
        buf[dst..dst + row_bytes].copy_from_slice(&last_row_copy);
    }
}

#[inline]
fn fill_row_lr_gutters(buf: &mut [u8], row_off: usize, g: AtlasTileGeom, tile_px: usize) {
    let first_px_off = (row_off + g.inner_x0) * 3;
    let first_rgb = [
        buf[first_px_off],
        buf[first_px_off + 1],
        buf[first_px_off + 2],
    ];
    let left_start = (row_off + g.tile_x0) * 3;
    for px in buf[left_start..first_px_off].as_chunks_mut::<3>().0 {
        *px = first_rgb;
    }
    let last_px_off = (row_off + g.inner_x1 - 1) * 3;
    let last_rgb = [buf[last_px_off], buf[last_px_off + 1], buf[last_px_off + 2]];
    let right_start = (row_off + g.inner_x1) * 3;
    let right_end = (row_off + g.tile_x0 + tile_px) * 3;
    for px in buf[right_start..right_end].as_chunks_mut::<3>().0 {
        *px = last_rgb;
    }
}

#[allow(clippy::type_complexity)]
fn bake_opaque_pbr_atlas(
    prefix: &str,
    resolution: u32,
    sources: &[OpaqueAtlasSource<'_>],
) -> Result<
    (
        Material,
        EmbeddedTextures,
        BTreeMap<(usize, u32), UvTileRect>,
    ),
    ModelError,
> {
    let n = sources.len();
    let grid = (n as f64).sqrt().ceil() as usize;
    let res = resolution as usize;
    let tile_px = res / grid;
    if tile_px < 16 {
        return Err(invalid(
            "atlas_resolution is too small for the number of opaque parts",
        ));
    }
    let pad_px = (tile_px / 32).clamp(2, 8);
    let inner_px = tile_px - 2 * pad_px;
    let inner_f = inner_px as f64;
    let res_f = res as f32;

    let mut tile_rects: BTreeMap<(usize, u32), UvTileRect> = BTreeMap::new();
    let mut tile_geoms: Vec<AtlasTileGeom> = Vec::with_capacity(n);
    let mut any_double_sided = false;

    // Collect all PNG decode jobs across all opaque sources and channels.
    // Channel index: 0 = albedo, 1 = mr, 2 = normal, 3 = ao.
    let mut decode_jobs: Vec<(usize, usize, &[u8])> = Vec::with_capacity(n * 4);
    for (idx, src) in sources.iter().enumerate() {
        let col = idx % grid;
        let row = idx / grid;
        let tile_x0 = col * tile_px;
        let tile_y0 = row * tile_px;
        let inner_x0 = tile_x0 + pad_px;
        let inner_y0 = tile_y0 + pad_px;
        let inner_x1 = inner_x0 + inner_px;
        let inner_y1 = inner_y0 + inner_px;

        tile_geoms.push(AtlasTileGeom {
            tile_x0,
            tile_y0,
            inner_x0,
            inner_y0,
            inner_x1,
            inner_y1,
        });
        tile_rects.insert(
            (src.part_idx, src.local_slot),
            UvTileRect {
                u_min: inner_x0 as f32 / res_f,
                v_min: inner_y0 as f32 / res_f,
                u_max: inner_x1 as f32 / res_f,
                v_max: inner_y1 as f32 / res_f,
            },
        );

        let mat = &src.material;
        any_double_sided |= mat.double_sided;

        let refs = [
            mat.base_color_texture.as_ref(),
            mat.metallic_roughness_texture.as_ref(),
            mat.normal_texture.as_ref(),
            mat.occlusion_texture.as_ref(),
        ];
        for (ch, tex_ref) in refs.into_iter().enumerate() {
            if let Some(tr) = tex_ref
                && let Some(bytes) = src.textures.get(&tr.uri)
            {
                decode_jobs.push((idx, ch, bytes.as_slice()));
            }
        }
    }

    // Parallel PNG decoding across all source textures via std::thread::scope.
    let decoded_results: Vec<Result<DecodedRgba, ModelError>> = if decode_jobs.len() > 1 {
        std::thread::scope(|scope| {
            let mut handles = Vec::with_capacity(decode_jobs.len() - 1);
            for &(_, _, bytes) in &decode_jobs[1..] {
                handles.push(scope.spawn(move || decode_png_to_rgba(bytes)));
            }
            let first = decode_png_to_rgba(decode_jobs[0].2);
            let mut out = Vec::with_capacity(decode_jobs.len());
            out.push(first);
            for h in handles {
                out.push(h.join().expect("atlas PNG decode worker panicked"));
            }
            out
        })
    } else if decode_jobs.len() == 1 {
        vec![decode_png_to_rgba(decode_jobs[0].2)]
    } else {
        Vec::new()
    };

    let mut decoded_per_src: Vec<[Option<DecodedRgba>; 4]> =
        (0..n).map(|_| [None, None, None, None]).collect();
    for ((src_idx, ch, _), res_img) in decode_jobs.into_iter().zip(decoded_results) {
        decoded_per_src[src_idx][ch] = Some(res_img?);
    }

    let any_normal = decoded_per_src.iter().any(|d| d[2].is_some());
    let any_ao = decoded_per_src.iter().any(|d| d[3].is_some());

    // Composite and encode all active atlas channels (albedo, mr, optional normal, optional ao)
    // completely in parallel via std::thread::scope!
    let tile_geoms_ref = tile_geoms.as_slice();
    let decoded_ref = decoded_per_src.as_slice();

    let build_albedo_png = || -> Result<Vec<u8>, ModelError> {
        let mut buf = vec![128u8; res * res * 3];
        for (idx, src) in sources.iter().enumerate() {
            let g = tile_geoms_ref[idx];
            let mat = &src.material;
            if let Some(tex) = &decoded_ref[idx][0] {
                let factor_is_unit = (mat.base_color[0] - 1.0).abs() <= 1e-4
                    && (mat.base_color[1] - 1.0).abs() <= 1e-4
                    && (mat.base_color[2] - 1.0).abs() <= 1e-4;
                let xs = tex.precompute_x_samples(inner_px);
                let bc0 = f64::from(mat.base_color[0]);
                let bc1 = f64::from(mat.base_color[1]);
                let bc2 = f64::from(mat.base_color[2]);
                for py in g.inner_y0..g.inner_y1 {
                    let lv = ((py - g.inner_y0) as f64 + 0.5) / inner_f;
                    let (row0, row1, ty) = tex.row_sample_params(lv);
                    let row_off = py * res;
                    let mut off = (row_off + g.inner_x0) * 3;
                    if factor_is_unit {
                        for &(x0_4, x1_4, tx) in &xs {
                            let s0 = tex.sample_channel(row0, row1, x0_4, x1_4, tx, ty, 0);
                            let s1 = tex.sample_channel(row0, row1, x0_4, x1_4, tx, ty, 1);
                            let s2 = tex.sample_channel(row0, row1, x0_4, x1_4, tx, ty, 2);
                            buf[off] = linear_to_u8(s0);
                            buf[off + 1] = linear_to_u8(s1);
                            buf[off + 2] = linear_to_u8(s2);
                            off += 3;
                        }
                    } else {
                        for &(x0_4, x1_4, tx) in &xs {
                            let s0 = tex.sample_channel(row0, row1, x0_4, x1_4, tx, ty, 0);
                            let s1 = tex.sample_channel(row0, row1, x0_4, x1_4, tx, ty, 1);
                            let s2 = tex.sample_channel(row0, row1, x0_4, x1_4, tx, ty, 2);
                            buf[off] = linear_to_srgb_u8(srgb_to_linear(s0) * bc0);
                            buf[off + 1] = linear_to_srgb_u8(srgb_to_linear(s1) * bc1);
                            buf[off + 2] = linear_to_srgb_u8(srgb_to_linear(s2) * bc2);
                            off += 3;
                        }
                    }
                    fill_row_lr_gutters(&mut buf, row_off, g, tile_px);
                }
                copy_tile_gutters(&mut buf, res, g, tile_px);
            } else {
                let solid = [
                    linear_to_srgb_u8(f64::from(mat.base_color[0])),
                    linear_to_srgb_u8(f64::from(mat.base_color[1])),
                    linear_to_srgb_u8(f64::from(mat.base_color[2])),
                ];
                fill_solid_tile(&mut buf, res, g, tile_px, solid);
            }
        }
        encode_rgb_png(resolution, &buf)
    };

    let build_mr_png = || -> Result<Vec<u8>, ModelError> {
        let mut buf = vec![0u8; res * res * 3];
        for px in buf.as_chunks_mut::<3>().0 {
            px[0] = 255;
            px[1] = 204;
            px[2] = 0;
        }
        for (idx, src) in sources.iter().enumerate() {
            let g = tile_geoms_ref[idx];
            let mat = &src.material;
            if let Some(tex) = &decoded_ref[idx][1] {
                let mr_factor_is_unit =
                    (mat.roughness - 1.0).abs() <= 1e-4 && (mat.metallic - 1.0).abs() <= 1e-4;
                let xs = tex.precompute_x_samples(inner_px);
                let rough = f64::from(mat.roughness);
                let metal = f64::from(mat.metallic);
                for py in g.inner_y0..g.inner_y1 {
                    let lv = ((py - g.inner_y0) as f64 + 0.5) / inner_f;
                    let (row0, row1, ty) = tex.row_sample_params(lv);
                    let row_off = py * res;
                    let mut off = (row_off + g.inner_x0) * 3;
                    if mr_factor_is_unit {
                        for &(x0_4, x1_4, tx) in &xs {
                            let s1 = tex.sample_channel(row0, row1, x0_4, x1_4, tx, ty, 1);
                            let s2 = tex.sample_channel(row0, row1, x0_4, x1_4, tx, ty, 2);
                            buf[off] = 255;
                            buf[off + 1] = linear_to_u8(s1);
                            buf[off + 2] = linear_to_u8(s2);
                            off += 3;
                        }
                    } else {
                        for &(x0_4, x1_4, tx) in &xs {
                            let s1 = tex.sample_channel(row0, row1, x0_4, x1_4, tx, ty, 1);
                            let s2 = tex.sample_channel(row0, row1, x0_4, x1_4, tx, ty, 2);
                            buf[off] = 255;
                            buf[off + 1] = linear_to_u8(s1 * rough);
                            buf[off + 2] = linear_to_u8(s2 * metal);
                            off += 3;
                        }
                    }
                    fill_row_lr_gutters(&mut buf, row_off, g, tile_px);
                }
                copy_tile_gutters(&mut buf, res, g, tile_px);
            } else {
                let solid = [
                    255u8,
                    linear_to_u8(f64::from(mat.roughness)),
                    linear_to_u8(f64::from(mat.metallic)),
                ];
                fill_solid_tile(&mut buf, res, g, tile_px, solid);
            }
        }
        encode_rgb_png(resolution, &buf)
    };

    let build_normal_png = || -> Result<Vec<u8>, ModelError> {
        let mut buf = vec![0u8; res * res * 3];
        for px in buf.as_chunks_mut::<3>().0 {
            px[0] = 128;
            px[1] = 128;
            px[2] = 255;
        }
        for (idx, g) in tile_geoms_ref.iter().copied().enumerate() {
            if let Some(tex) = &decoded_ref[idx][2] {
                let xs = tex.precompute_x_samples(inner_px);
                for py in g.inner_y0..g.inner_y1 {
                    let lv = ((py - g.inner_y0) as f64 + 0.5) / inner_f;
                    let (row0, row1, ty) = tex.row_sample_params(lv);
                    let row_off = py * res;
                    let mut off = (row_off + g.inner_x0) * 3;
                    for &(x0_4, x1_4, tx) in &xs {
                        let s0 = tex.sample_channel(row0, row1, x0_4, x1_4, tx, ty, 0);
                        let s1 = tex.sample_channel(row0, row1, x0_4, x1_4, tx, ty, 1);
                        let s2 = tex.sample_channel(row0, row1, x0_4, x1_4, tx, ty, 2);
                        buf[off] = linear_to_u8(s0);
                        buf[off + 1] = linear_to_u8(s1);
                        buf[off + 2] = linear_to_u8(s2);
                        off += 3;
                    }
                    fill_row_lr_gutters(&mut buf, row_off, g, tile_px);
                }
                copy_tile_gutters(&mut buf, res, g, tile_px);
            }
        }
        encode_rgb_png(resolution, &buf)
    };

    let build_ao_png = || -> Result<Vec<u8>, ModelError> {
        let mut buf = vec![255u8; res * res * 3];
        for (idx, g) in tile_geoms_ref.iter().copied().enumerate() {
            if let Some(tex) = &decoded_ref[idx][3] {
                let xs = tex.precompute_x_samples(inner_px);
                for py in g.inner_y0..g.inner_y1 {
                    let lv = ((py - g.inner_y0) as f64 + 0.5) / inner_f;
                    let (row0, row1, ty) = tex.row_sample_params(lv);
                    let row_off = py * res;
                    let mut off = (row_off + g.inner_x0) * 3;
                    for &(x0_4, x1_4, tx) in &xs {
                        let v = linear_to_u8(tex.sample_channel(row0, row1, x0_4, x1_4, tx, ty, 0));
                        buf[off] = v;
                        buf[off + 1] = v;
                        buf[off + 2] = v;
                        off += 3;
                    }
                    fill_row_lr_gutters(&mut buf, row_off, g, tile_px);
                }
                copy_tile_gutters(&mut buf, res, g, tile_px);
            }
        }
        encode_rgb_png(resolution, &buf)
    };

    let (albedo_png, mr_png, normal_png, ao_png) = std::thread::scope(|scope| {
        let h_m = scope.spawn(build_mr_png);
        let h_n = any_normal.then(|| scope.spawn(build_normal_png));
        let h_o = any_ao.then(|| scope.spawn(build_ao_png));
        let albedo_res = build_albedo_png();
        (
            albedo_res,
            h_m.join().expect("MR atlas worker panicked"),
            h_n.map(|h| h.join().expect("normal atlas worker panicked")),
            h_o.map(|h| h.join().expect("AO atlas worker panicked")),
        )
    });

    let albedo_uri = format!("{prefix}_opaque_albedo.png");
    let mr_uri = format!("{prefix}_opaque_mr.png");
    let normal_uri = format!("{prefix}_opaque_normal.png");
    let ao_uri = format!("{prefix}_opaque_ao.png");

    let mut embedded = EmbeddedTextures::new();
    embedded.insert(albedo_uri.clone(), albedo_png?);
    embedded.insert(mr_uri.clone(), mr_png?);
    if let Some(n_png) = normal_png {
        embedded.insert(normal_uri.clone(), n_png?);
    }
    if let Some(o_png) = ao_png {
        embedded.insert(ao_uri.clone(), o_png?);
    }

    let atlas_mat = Material {
        name: Some(format!("{prefix}_opaque_atlas")),
        base_color: [1.0, 1.0, 1.0, 1.0],
        metallic: 1.0,
        roughness: 1.0,
        double_sided: any_double_sided,
        alpha_mode: Some(AlphaMode::Opaque),
        alpha_cutoff: 0.5,
        base_color_texture: Some(TextureReference {
            uri: albedo_uri,
            tex_coord: 0,
        }),
        metallic_roughness_texture: Some(TextureReference {
            uri: mr_uri,
            tex_coord: 0,
        }),
        normal_texture: any_normal.then_some(TextureReference {
            uri: normal_uri,
            tex_coord: 0,
        }),
        emissive_factor: [0.0, 0.0, 0.0],
        normal_scale: any_normal.then_some(1.0),
        occlusion_texture: any_ao.then_some(TextureReference {
            uri: ao_uri,
            tex_coord: 0,
        }),
        occlusion_strength: any_ao.then_some(1.0),
        ..Material::default()
    };

    Ok((atlas_mat, embedded, tile_rects))
}

// ============================================================================
// Direct Skinned GLB 2.0 & MOLDPAK1 Builder (Supports Open / Alpha-Card Parts)
// ============================================================================

fn push_pad4(data: &mut Vec<u8>) {
    while !data.len().is_multiple_of(4) {
        data.push(0);
    }
}

fn push_f32_accessor<const N: usize>(
    views: &mut Vec<Value>,
    accessors: &mut Vec<Value>,
    data: &mut Vec<u8>,
    values: &[[f32; N]],
    kind: &str,
    bounds: bool,
    vertex_target: bool,
) -> usize {
    push_pad4(data);
    let start = data.len();
    data.reserve(values.len() * N * 4);
    for v in values {
        for x in v {
            data.extend_from_slice(&x.to_le_bytes());
        }
    }
    let view_idx = views.len();
    let mut view = json!({
        "buffer": 0,
        "byteOffset": start,
        "byteLength": data.len() - start
    });
    if vertex_target {
        view["target"] = json!(34962);
    }
    views.push(view);

    let acc_idx = accessors.len();
    let mut acc = json!({
        "bufferView": view_idx,
        "componentType": 5126,
        "count": values.len(),
        "type": kind
    });
    if bounds && !values.is_empty() {
        let mut lo = [f32::INFINITY; N];
        let mut hi = [f32::NEG_INFINITY; N];
        for v in values {
            for ((lo_i, hi_i), &val) in lo.iter_mut().zip(&mut hi).zip(v) {
                *lo_i = lo_i.min(val);
                *hi_i = hi_i.max(val);
            }
        }
        acc["min"] = json!(lo.as_slice());
        acc["max"] = json!(hi.as_slice());
    }
    accessors.push(acc);
    acc_idx
}

fn push_u16_vec4_accessor(
    views: &mut Vec<Value>,
    accessors: &mut Vec<Value>,
    data: &mut Vec<u8>,
    values: &[[u16; 4]],
) -> usize {
    push_pad4(data);
    let start = data.len();
    data.reserve(values.len() * 8);
    for v in values {
        for x in v {
            data.extend_from_slice(&x.to_le_bytes());
        }
    }
    let view_idx = views.len();
    views.push(json!({
        "buffer": 0,
        "byteOffset": start,
        "byteLength": data.len() - start,
        "target": 34962
    }));
    let acc_idx = accessors.len();
    accessors.push(json!({
        "bufferView": view_idx,
        "componentType": 5123,
        "count": values.len(),
        "type": "VEC4"
    }));
    acc_idx
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn build_composed_glb_and_pack_asset(
    asset_name: &str,
    mesh: &PolyMesh,
    skin: &Definition,
    materials_map: &BTreeMap<u32, Material>,
    embedded_textures: &EmbeddedTextures,
    ragdoll_capsules: Vec<PackRagdollCapsule>,
    sockets: Vec<PackSocket>,
    rest_normals: Vec<[[f32; 3]; 3]>,
    face_tris: Vec<(FaceId, [usize; 3])>,
    morph_dense_offsets: Vec<Vec<[f32; 3]>>,
    morph_corner_normals: Vec<Vec<[[f32; 3]; 3]>>,
) -> Result<(Vec<u8>, PackAsset, usize), ModelError> {
    let total_triangles = face_tris.len();
    let v_lookup = crate::fast_hash::VertexLookup::from_vertices(&mesh.vertices);
    let v_positions: Vec<[f32; 3]> = mesh.vertices.values().copied().collect();
    let v_count = v_positions.len();

    // Pack per-vertex GPU skin weights (1..=4 influences -> [u16; 4], [f32; 4]).
    let mut packed_skin: Vec<([u16; 4], [f32; 4])> = Vec::with_capacity(v_count);
    for (vi, infs) in skin.weights.iter().enumerate() {
        let mut j = [0u16; 4];
        let mut w = [0.0f32; 4];
        for (slot, inf) in infs.iter().enumerate() {
            j[slot] = u16::try_from(inf.bone)
                .map_err(|_| invalid(format!("vertex {vi} bone index {} exceeds u16", inf.bone)))?;
            w[slot] = inf.weight;
        }
        packed_skin.push((j, w));
    }

    // Group triangles deterministically by ascending material slot.
    let mut groups_map: BTreeMap<u32, Vec<(FaceId, [usize; 3], usize)>> = BTreeMap::new();
    for (ti, (fid, corners)) in face_tris.into_iter().enumerate() {
        groups_map
            .entry(mesh.faces[&fid].material)
            .or_default()
            .push((fid, corners, ti));
    }
    let groups: Vec<(u32, Vec<(FaceId, [usize; 3], usize)>)> = groups_map.into_iter().collect();

    // Compute tangent frames for all primitives in parallel when there are multiple draw calls.
    let group_tangents: Vec<(Vec<[[f32; 4]; 3]>, bool)> = if groups.len() > 1 {
        let v_lookup_ref = &v_lookup;
        let v_pos_ref = v_positions.as_slice();
        let rest_ref = rest_normals.as_slice();
        std::thread::scope(|scope| {
            let mut handles = Vec::with_capacity(groups.len() - 1);
            for (_, tris) in &groups[1..] {
                let tris_ref = tris.as_slice();
                handles.push(scope.spawn(move || {
                    compute_composed_tangents(mesh, v_lookup_ref, v_pos_ref, rest_ref, tris_ref)
                }));
            }
            let first =
                compute_composed_tangents(mesh, v_lookup_ref, v_pos_ref, rest_ref, &groups[0].1);
            let mut out = Vec::with_capacity(groups.len());
            out.push(first);
            for h in handles {
                out.push(h.join().expect("tangent worker panicked"));
            }
            out
        })
    } else if groups.len() == 1 {
        vec![compute_composed_tangents(
            mesh,
            &v_lookup,
            &v_positions,
            &rest_normals,
            &groups[0].1,
        )]
    } else {
        Vec::new()
    };

    let has_uv1 = !mesh.game_attributes.uv1.is_empty();
    let has_colors = !mesh.game_attributes.colors.is_empty();

    // GLB binary accumulators (pre-sized to avoid repeated multi-MB reallocations).
    let tex_bytes_est: usize = embedded_textures.values().map(Vec::len).sum();
    let total_corners_est = total_triangles * 3;
    let mut data: Vec<u8> = Vec::with_capacity(tex_bytes_est + total_corners_est * 72);
    let mut views: Vec<Value> = Vec::new();
    let mut accessors: Vec<Value> = Vec::new();
    let mut primitives: Vec<Value> = Vec::new();
    let mut glb_materials: Vec<Value> = Vec::new();
    let mut glb_images: Vec<Value> = Vec::new();
    let mut glb_textures: Vec<Value> = Vec::new();
    let mut embedded_image_cache: Vec<(&[u8], usize)> = Vec::new();

    // MOLDPAK1 accumulators.
    let mut pack_materials: Vec<Material> = Vec::with_capacity(groups.len());
    let mut pack_positions: Vec<[f32; 3]> = Vec::with_capacity(v_count);
    let mut pack_normals: Vec<[f32; 3]> = Vec::with_capacity(v_count);
    let mut pack_uvs: Vec<[f32; 2]> = Vec::with_capacity(v_count);
    let mut pack_tangents: Vec<[f32; 4]> = Vec::with_capacity(v_count);
    let mut pack_colors: Vec<[f32; 4]> = if has_colors {
        Vec::with_capacity(v_count)
    } else {
        Vec::new()
    };
    let mut pack_indices: Vec<u32> = Vec::with_capacity(total_corners_est);
    let mut pack_submeshes: Vec<PackSubMesh> = Vec::with_capacity(groups.len());
    let mut pack_joints: Vec<[u16; 4]> = Vec::with_capacity(v_count);
    let mut pack_weights: Vec<[f32; 4]> = Vec::with_capacity(v_count);
    let mut pack_morph_targets: Vec<PackMorphTarget> = skin
        .morph_targets
        .iter()
        .map(|m| PackMorphTarget {
            name: m.name.clone(),
            position_deltas: Vec::with_capacity(v_count),
            normal_deltas: Vec::with_capacity(v_count),
        })
        .collect();
    let mut min_b = [f32::INFINITY; 3];
    let mut max_b = [f32::NEG_INFINITY; 3];

    type ComposedPackKey = (
        [u32; 3],
        [u32; 3],
        [u32; 2],
        [u32; 4],
        [u32; 4],
        [u16; 4],
        [u32; 4],
    );

    for ((mat_slot, tris), (tangents, mikk_ok)) in groups.into_iter().zip(group_tangents) {
        let mat = materials_map
            .get(&mat_slot)
            .cloned()
            .unwrap_or_else(|| Material {
                name: Some(format!("material_{mat_slot}")),
                ..Material::default()
            });
        let mat_index = glb_materials.len();
        pack_materials.push(mat.clone());

        // Build GLB material JSON with embedded bufferView PNGs.
        let alpha_mode = effective_alpha_mode(&mat);
        let fallback_name = format!("material_{mat_slot}");
        let mat_name = mat.name.as_deref().unwrap_or(&fallback_name);
        let mut mat_json = json!({
            "name": mat_name,
            "pbrMetallicRoughness": {
                "baseColorFactor": mat.base_color,
                "metallicFactor": mat.metallic,
                "roughnessFactor": mat.roughness
            },
            "doubleSided": mat.double_sided,
            "alphaMode": alpha_mode
        });
        if alpha_mode == AlphaMode::Mask {
            mat_json["alphaCutoff"] = json!(mat.alpha_cutoff);
        }
        if mat.emissive_factor.iter().any(|&c| c > 0.0) {
            mat_json["emissiveFactor"] = json!(mat.emissive_factor);
        }
        for (tex_ref, field, is_pbr) in [
            (&mat.base_color_texture, "baseColorTexture", true),
            (
                &mat.metallic_roughness_texture,
                "metallicRoughnessTexture",
                true,
            ),
            (&mat.normal_texture, "normalTexture", false),
            (&mat.occlusion_texture, "occlusionTexture", false),
        ] {
            if let Some(tr) = tex_ref {
                let image_index = if let Some(png_bytes) = embedded_textures.get(&tr.uri) {
                    if let Some((_, existing)) = embedded_image_cache
                        .iter()
                        .find(|(prior, _)| *prior == png_bytes.as_slice())
                    {
                        *existing
                    } else {
                        push_pad4(&mut data);
                        let view_idx = views.len();
                        views.push(json!({
                            "buffer": 0,
                            "byteOffset": data.len(),
                            "byteLength": png_bytes.len()
                        }));
                        data.extend_from_slice(png_bytes);
                        push_pad4(&mut data);
                        let idx = glb_images.len();
                        glb_images.push(json!({
                            "bufferView": view_idx,
                            "mimeType": "image/png"
                        }));
                        embedded_image_cache.push((png_bytes.as_slice(), idx));
                        idx
                    }
                } else {
                    let idx = glb_images.len();
                    glb_images.push(json!({"uri": tr.uri}));
                    idx
                };
                let tex_idx = glb_textures.len();
                glb_textures.push(json!({"source": image_index}));
                let mut info = json!({"index": tex_idx, "texCoord": tr.tex_coord});
                if !is_pbr
                    && field == "normalTexture"
                    && let Some(scale) = mat.normal_scale
                {
                    info["scale"] = json!(scale);
                }
                if !is_pbr
                    && field == "occlusionTexture"
                    && let Some(strength) = mat.occlusion_strength
                {
                    info["strength"] = json!(strength);
                }
                if is_pbr {
                    mat_json["pbrMetallicRoughness"][field] = info;
                } else {
                    mat_json[field] = info;
                }
            }
        }
        glb_materials.push(mat_json);

        let corner_count = tris.len() * 3;

        let mut prim_pos: Vec<[f32; 3]> = Vec::with_capacity(corner_count);
        let mut prim_norm: Vec<[f32; 3]> = Vec::with_capacity(corner_count);
        let mut prim_uv0: Vec<[f32; 2]> = Vec::with_capacity(corner_count);
        let mut prim_tan: Vec<[f32; 4]> = Vec::with_capacity(corner_count);
        let mut prim_uv1: Vec<[f32; 2]> = if has_uv1 {
            Vec::with_capacity(corner_count)
        } else {
            Vec::new()
        };
        let mut prim_col: Vec<[f32; 4]> = if has_colors {
            Vec::with_capacity(corner_count)
        } else {
            Vec::new()
        };
        let mut prim_joints: Vec<[u16; 4]> = Vec::with_capacity(corner_count);
        let mut prim_weights: Vec<[f32; 4]> = Vec::with_capacity(corner_count);
        let mut prim_corners: Vec<(usize, usize, usize)> = Vec::with_capacity(corner_count);

        let sub_index_offset = u32::try_from(pack_indices.len())
            .map_err(|_| invalid("composed PackMesh index count exceeds u32"))?;
        let mut pack_vmap =
            crate::fast_hash::map_with_capacity::<ComposedPackKey, u32>(corner_count / 2 + 1);

        for (local_ti, &(fid, corners, global_ti)) in tris.iter().enumerate() {
            let face = &mesh.faces[&fid];
            let face_uv1 = if has_uv1 {
                mesh.game_attributes.uv1.get(&fid)
            } else {
                None
            };
            let face_col = if has_colors {
                mesh.game_attributes.colors.get(&fid)
            } else {
                None
            };
            for (k, &corner) in corners.iter().enumerate() {
                let vid = face.vertices[corner];
                let v_ord = v_lookup.get(vid).unwrap() as usize;
                let pos = v_positions[v_ord];
                let norm = rest_normals[global_ti][k];
                let uv0 = face.corner_uvs[corner];
                let tan = tangents[local_ti][k];
                let (j, w) = packed_skin[v_ord];
                let col = if has_colors {
                    face_col.map_or([1.0f32; 4], |v| v[corner])
                } else {
                    [0.0f32; 4]
                };

                prim_pos.push(pos);
                prim_norm.push(norm);
                prim_uv0.push(uv0);
                prim_tan.push(tan);
                if has_uv1 {
                    prim_uv1.push(face_uv1.map_or([0.0f32; 2], |v| v[corner]));
                }
                if has_colors {
                    prim_col.push(col);
                }
                prim_joints.push(j);
                prim_weights.push(w);
                prim_corners.push((v_ord, global_ti, k));

                // Deduplicate into MOLDPAK1 GPU buffers.
                for axis in 0..3 {
                    min_b[axis] = min_b[axis].min(pos[axis]);
                    max_b[axis] = max_b[axis].max(pos[axis]);
                }
                let pkey: ComposedPackKey = (
                    pos.map(f32::to_bits),
                    norm.map(f32::to_bits),
                    uv0.map(f32::to_bits),
                    tan.map(f32::to_bits),
                    if has_colors {
                        col.map(f32::to_bits)
                    } else {
                        [0u32; 4]
                    },
                    j,
                    w.map(f32::to_bits),
                );
                let vert_idx = if let Some(&existing) = pack_vmap.get(&pkey) {
                    existing
                } else {
                    let next = u32::try_from(pack_positions.len())
                        .map_err(|_| invalid("composed PackMesh vertex count exceeds u32"))?;
                    pack_positions.push(pos);
                    pack_normals.push(norm);
                    pack_uvs.push(uv0);
                    pack_tangents.push(tan);
                    if has_colors {
                        pack_colors.push(col);
                    }
                    pack_joints.push(j);
                    pack_weights.push(w);
                    for (mi, dst) in pack_morph_targets.iter_mut().enumerate() {
                        dst.position_deltas.push(morph_dense_offsets[mi][v_ord]);
                        let mn = morph_corner_normals[mi][global_ti][k];
                        dst.normal_deltas
                            .push([mn[0] - norm[0], mn[1] - norm[1], mn[2] - norm[2]]);
                    }
                    pack_vmap.insert(pkey, next);
                    next
                };
                pack_indices.push(vert_idx);
            }
        }

        let sub_end_index = u32::try_from(pack_indices.len())
            .map_err(|_| invalid("composed PackMesh index count exceeds u32"))?;
        pack_submeshes.push(PackSubMesh {
            material_index: mat_index as u32,
            material_slot: mat_slot,
            index_offset: sub_index_offset,
            index_count: sub_end_index - sub_index_offset,
        });

        // Write GLB primitive attributes.
        let pos_acc = push_f32_accessor(
            &mut views,
            &mut accessors,
            &mut data,
            &prim_pos,
            "VEC3",
            true,
            true,
        );
        let norm_acc = push_f32_accessor(
            &mut views,
            &mut accessors,
            &mut data,
            &prim_norm,
            "VEC3",
            false,
            true,
        );
        let uv0_acc = push_f32_accessor(
            &mut views,
            &mut accessors,
            &mut data,
            &prim_uv0,
            "VEC2",
            false,
            true,
        );
        let tan_acc = push_f32_accessor(
            &mut views,
            &mut accessors,
            &mut data,
            &prim_tan,
            "VEC4",
            false,
            true,
        );
        let joints_acc =
            push_u16_vec4_accessor(&mut views, &mut accessors, &mut data, &prim_joints);
        let weights_acc = push_f32_accessor(
            &mut views,
            &mut accessors,
            &mut data,
            &prim_weights,
            "VEC4",
            false,
            true,
        );

        let mut attrs = json!({
            "POSITION": pos_acc,
            "NORMAL": norm_acc,
            "TEXCOORD_0": uv0_acc,
            "TANGENT": tan_acc,
            "JOINTS_0": joints_acc,
            "WEIGHTS_0": weights_acc
        });
        if has_uv1 {
            let uv1_acc = push_f32_accessor(
                &mut views,
                &mut accessors,
                &mut data,
                &prim_uv1,
                "VEC2",
                false,
                true,
            );
            attrs["TEXCOORD_1"] = json!(uv1_acc);
        }
        if has_colors {
            let col_acc = push_f32_accessor(
                &mut views,
                &mut accessors,
                &mut data,
                &prim_col,
                "VEC4",
                false,
                true,
            );
            attrs["COLOR_0"] = json!(col_acc);
        }

        let mut prim = json!({
            "attributes": attrs,
            "material": mat_index,
            "mode": 4,
            "extras": {
                "geometryTangentSpace": if mikk_ok { "MIKKTSPACE" } else { "ORTHOGONAL_FALLBACK" }
            }
        });

        // Dense seam-split morph targets on this primitive.
        if !skin.morph_targets.is_empty() {
            let mut targets_json = Vec::with_capacity(skin.morph_targets.len());
            for (mi, dense_pos) in morph_dense_offsets.iter().enumerate() {
                let m_pos: Vec<[f32; 3]> = prim_corners
                    .iter()
                    .map(|&(v_ord, _, _)| dense_pos[v_ord])
                    .collect();
                let m_norm: Vec<[f32; 3]> = prim_corners
                    .iter()
                    .map(|&(_, gti, k)| {
                        let mn = morph_corner_normals[mi][gti][k];
                        let bn = rest_normals[gti][k];
                        [mn[0] - bn[0], mn[1] - bn[1], mn[2] - bn[2]]
                    })
                    .collect();
                let pa = push_f32_accessor(
                    &mut views,
                    &mut accessors,
                    &mut data,
                    &m_pos,
                    "VEC3",
                    true,
                    true,
                );
                let na = push_f32_accessor(
                    &mut views,
                    &mut accessors,
                    &mut data,
                    &m_norm,
                    "VEC3",
                    false,
                    true,
                );
                targets_json.push(json!({"POSITION": pa, "NORMAL": na}));
            }
            prim["targets"] = json!(targets_json);
        }

        primitives.push(prim);
    }

    // Build shared skeleton inverseBindMatrices & GLB nodes.
    let inv_binds = character_skin::inverse_bind_matrices(skin);
    let ibm_acc = push_f32_accessor(
        &mut views,
        &mut accessors,
        &mut data,
        &inv_binds,
        "MAT4",
        false,
        false,
    );

    let mut nodes = vec![
        json!({
            "name": asset_name,
            "rotation": [-std::f64::consts::FRAC_1_SQRT_2, 0.0, 0.0, std::f64::consts::FRAC_1_SQRT_2],
            "children": []
        }),
        json!({
            "name": format!("{asset_name}_skin"),
            "mesh": 0,
            "skin": 0
        }),
    ];
    for bone in &skin.bones {
        nodes.push(json!({
            "name": bone.name,
            "translation": bone.rest_local.translation,
            "rotation": frame_quaternion(&bone.rest_local),
            "children": []
        }));
    }
    for (i, bone) in skin.bones.iter().enumerate() {
        let parent_node = bone.parent.map_or(0, |p| p as usize + 2);
        nodes[parent_node]["children"]
            .as_array_mut()
            .unwrap()
            .push(json!(i + 2));
    }
    for node in &mut nodes {
        if node["children"].as_array().is_some_and(Vec::is_empty) {
            node.as_object_mut().unwrap().remove("children");
        }
    }

    // Build animations.
    let mut animations = Vec::with_capacity(skin.clips.len());
    for clip in &skin.clips {
        let times: Vec<[f32; 1]> = clip.keys.iter().map(|k| [k.time]).collect();
        let input_acc = push_f32_accessor(
            &mut views,
            &mut accessors,
            &mut data,
            &times,
            "SCALAR",
            true,
            false,
        );
        let mut samplers =
            Vec::with_capacity(skin.bones.len() * 2 + usize::from(!skin.morph_targets.is_empty()));
        let mut channels =
            Vec::with_capacity(skin.bones.len() * 2 + usize::from(!skin.morph_targets.is_empty()));
        for (i, bone) in skin.bones.iter().enumerate() {
            let translations: Vec<[f32; 3]> = clip
                .keys
                .iter()
                .map(|k| {
                    k.pose
                        .local_transforms
                        .get(i)
                        .unwrap_or(&bone.rest_local)
                        .translation
                })
                .collect();
            let t_out = push_f32_accessor(
                &mut views,
                &mut accessors,
                &mut data,
                &translations,
                "VEC3",
                false,
                false,
            );
            let t_sampler = samplers.len();
            samplers.push(json!({"input": input_acc, "output": t_out, "interpolation": "STEP"}));
            channels.push(json!({
                "sampler": t_sampler,
                "target": {"node": i + 2, "path": "translation"}
            }));

            let rotations: Vec<[f32; 4]> = clip
                .keys
                .iter()
                .map(|k| {
                    frame_quaternion(k.pose.local_transforms.get(i).unwrap_or(&bone.rest_local))
                })
                .collect();
            let r_out = push_f32_accessor(
                &mut views,
                &mut accessors,
                &mut data,
                &rotations,
                "VEC4",
                false,
                false,
            );
            let r_sampler = samplers.len();
            samplers.push(json!({"input": input_acc, "output": r_out, "interpolation": "STEP"}));
            channels.push(json!({
                "sampler": r_sampler,
                "target": {"node": i + 2, "path": "rotation"}
            }));
        }
        if !skin.morph_targets.is_empty() {
            let m_vals: Vec<[f32; 1]> = clip
                .keys
                .iter()
                .flat_map(|k| {
                    skin.morph_targets
                        .iter()
                        .map(|m| [k.pose.morph_weights.get(&m.name).copied().unwrap_or(0.0)])
                })
                .collect();
            let m_out = push_f32_accessor(
                &mut views,
                &mut accessors,
                &mut data,
                &m_vals,
                "SCALAR",
                false,
                false,
            );
            let m_sampler = samplers.len();
            samplers.push(json!({"input": input_acc, "output": m_out, "interpolation": "STEP"}));
            channels.push(json!({
                "sampler": m_sampler,
                "target": {"node": 1, "path": "weights"}
            }));
        }
        animations.push(json!({
            "name": clip.name,
            "samplers": samplers,
            "channels": channels
        }));
    }

    push_pad4(&mut data);

    let mut mesh_json = json!({
        "name": asset_name,
        "primitives": primitives,
        "extras": {
            "geometryCharacterBinding": skin.binding
        }
    });
    if !skin.morph_targets.is_empty() {
        mesh_json["weights"] = json!(vec![0.0_f32; skin.morph_targets.len()]);
        mesh_json["extras"]["targetNames"] = json!(
            skin.morph_targets
                .iter()
                .map(|m| &m.name)
                .collect::<Vec<_>>()
        );
    }

    let mut root = json!({
        "asset": {"version": "2.0", "generator": "geometry character composer"},
        "scene": 0,
        "scenes": [{"nodes": [0, 1]}],
        "nodes": nodes,
        "meshes": [mesh_json],
        "materials": glb_materials,
        "skins": [{
            "name": format!("{asset_name}_skin"),
            "joints": (2..skin.bones.len() + 2).collect::<Vec<_>>(),
            "inverseBindMatrices": ibm_acc
        }],
        "buffers": [{"byteLength": data.len()}],
        "bufferViews": views,
        "accessors": accessors
    });
    if !glb_images.is_empty() {
        root["images"] = json!(glb_images);
        root["textures"] = json!(glb_textures);
    }
    if !animations.is_empty() {
        root["animations"] = json!(animations);
    }

    let mut json_bytes = serde_json::to_vec(&root).map_err(|e| invalid(e.to_string()))?;
    while !json_bytes.len().is_multiple_of(4) {
        json_bytes.push(b' ');
    }
    let total_size = u32::try_from(28 + json_bytes.len() + data.len())
        .map_err(|_| unsupported("composed character GLB exceeds u32 byte limit"))?;
    let mut glb_bytes = Vec::with_capacity(total_size as usize);
    glb_bytes.extend_from_slice(b"glTF");
    glb_bytes.extend_from_slice(&2u32.to_le_bytes());
    glb_bytes.extend_from_slice(&total_size.to_le_bytes());
    glb_bytes.extend_from_slice(&(json_bytes.len() as u32).to_le_bytes());
    glb_bytes.extend_from_slice(&0x4e4f_534au32.to_le_bytes());
    glb_bytes.extend_from_slice(&json_bytes);
    glb_bytes.extend_from_slice(&(data.len() as u32).to_le_bytes());
    glb_bytes.extend_from_slice(&0x004e_4942u32.to_le_bytes());
    glb_bytes.extend_from_slice(&data);

    // Build PackAsset.
    let pack_bones: Vec<PackBone> = skin
        .bones
        .iter()
        .zip(inv_binds)
        .enumerate()
        .map(|(i, (b, ibm))| PackBone {
            index: i as u32,
            name: b.name.clone(),
            parent: b.parent,
            rest_translation: b.rest_local.translation,
            rest_rotation: b.rest_local.rotation,
            inverse_bind_matrix: ibm,
        })
        .collect();

    let pack_textures: Vec<PackTexture> = embedded_textures
        .iter()
        .map(|(uri, png_bytes)| PackTexture {
            uri: uri.clone(),
            png_bytes: png_bytes.clone(),
        })
        .collect();

    let pack_lod0 = PackMesh {
        name: format!("{asset_name}_LOD0"),
        lod_level: 0,
        positions: pack_positions,
        normals: pack_normals,
        uvs: pack_uvs,
        tangents: pack_tangents,
        colors: pack_colors,
        indices: pack_indices,
        submeshes: pack_submeshes,
        bounds: (min_b, max_b),
        max_distance_error: 0.0,
        max_normal_error_deg: 0.0,
    };

    let pack_skin = PackSkin {
        bones: pack_bones,
        joints: pack_joints,
        weights: pack_weights,
        morph_targets: pack_morph_targets,
        clips: skin.clips.clone(),
        ragdoll_capsules,
        sockets,
    };

    let pack_asset = PackAsset {
        name: asset_name.to_owned(),
        materials: pack_materials,
        textures: pack_textures,
        lods: vec![pack_lod0],
        colliders: Vec::new(),
        skin: Some(pack_skin),
    };

    Ok((glb_bytes, pack_asset, total_triangles))
}

// ============================================================================
// Public Entry Point
// ============================================================================

/// Composes a rigged base character (`body`) and arbitrary skinned or rigidly-bound
/// attachments (`tunic`, `helmet`, `hair`, weapons, etc.) into one unified multi-material
/// skinned character sharing a single skeleton, clips, morph targets, and optional opaque
/// PBR texture atlas, producing both a valid glTF 2.0 `.glb` and a `MOLDPAK1` [`PackAsset`].
pub fn compose_skinned_character(
    body: &CharacterPartInput,
    attachments: &[CharacterPartInput],
    options: &ComposeCharacterOptions,
) -> Result<ComposedCharacterResult, ModelError> {
    if options.name.is_empty()
        || options.name.chars().count() > 128
        || options.name.chars().any(char::is_control)
    {
        return Err(invalid(
            "compose_skinned_character options.name must be 1..=128 non-control characters",
        ));
    }
    if !(128..=2048).contains(&options.atlas_resolution) {
        return Err(invalid(
            "compose_skinned_character options.atlas_resolution must be in 128..=2048",
        ));
    }

    let base_skin = body.skin.as_ref().ok_or_else(|| {
        invalid("compose_skinned_character requires body.skin to be Some(base_skin)")
    })?;
    if base_skin.bones.is_empty() {
        return Err(invalid(
            "base character skeleton must have at least one bone",
        ));
    }
    if body.mesh.vertices.is_empty() || body.mesh.faces.is_empty() {
        return Err(invalid("base character body mesh must be non-empty"));
    }
    if base_skin.weights.len() != body.mesh.vertices.len() {
        return Err(invalid(format!(
            "body skin weight count ({}) does not match body vertex count ({})",
            base_skin.weights.len(),
            body.mesh.vertices.len()
        )));
    }

    // Build deterministic bone_name -> base_bone_index lookup.
    let mut base_bone_map: BTreeMap<String, u32> = BTreeMap::new();
    for (idx, bone) in base_skin.bones.iter().enumerate() {
        let bone_idx =
            u32::try_from(idx).map_err(|_| invalid("base skeleton bone index exceeds u32"))?;
        if base_bone_map.insert(bone.name.clone(), bone_idx).is_some() {
            return Err(invalid(format!(
                "duplicate bone name '{}' in base skeleton",
                bone.name
            )));
        }
    }

    // Validate sockets against the base skeleton.
    for socket in &options.sockets {
        if socket.name.is_empty() || socket.name.chars().any(char::is_control) {
            return Err(invalid(
                "socket name must be non-empty without control characters",
            ));
        }
        let bone_idx = socket.bone_index as usize;
        if bone_idx >= base_skin.bones.len() {
            return Err(invalid(format!(
                "socket '{}' bone_index {} out of bounds ({})",
                socket.name,
                socket.bone_index,
                base_skin.bones.len()
            )));
        }
        if base_skin.bones[bone_idx].name != socket.bone_name {
            return Err(invalid(format!(
                "socket '{}' bone_name '{}' does not match base bone '{}' at index {}",
                socket.name, socket.bone_name, base_skin.bones[bone_idx].name, socket.bone_index
            )));
        }
        if socket.local_translation.iter().any(|x| !x.is_finite())
            || socket.local_rotation_quat.iter().any(|x| !x.is_finite())
        {
            return Err(invalid(format!(
                "socket '{}' has non-finite transform",
                socket.name
            )));
        }
    }

    let all_parts: Vec<&CharacterPartInput> =
        std::iter::once(body).chain(attachments.iter()).collect();
    let allow_self_intersections = all_parts.iter().any(|p| p.allow_self_intersections);

    // Validate each part's geometry in parallel (reporting first error in deterministic part order)
    // and resolve its bone-binding strategy.
    enum PartBinding {
        BaseBody,
        RemappedSkin(Vec<u32>),
        RigidBone(u32),
    }

    for part in &all_parts {
        if part.mesh.vertices.is_empty() || part.mesh.faces.is_empty() {
            return Err(invalid(format!(
                "character part '{}' mesh must be non-empty",
                part.name
            )));
        }
    }

    let validation_results: Vec<Result<(), ModelError>> = if all_parts.len() > 1 {
        std::thread::scope(|scope| {
            let mut handles = Vec::with_capacity(all_parts.len() - 1);
            for &part in &all_parts[1..] {
                handles.push(scope.spawn(move || {
                    if part.allow_self_intersections {
                        validate_topology(&part.mesh)
                    } else {
                        validate(&part.mesh)
                    }
                }));
            }
            let first = if all_parts[0].allow_self_intersections {
                validate_topology(&all_parts[0].mesh)
            } else {
                validate(&all_parts[0].mesh)
            };
            let mut out = Vec::with_capacity(all_parts.len());
            out.push(first);
            for h in handles {
                out.push(h.join().expect("part validation worker panicked"));
            }
            out
        })
    } else {
        vec![if all_parts[0].allow_self_intersections {
            validate_topology(&all_parts[0].mesh)
        } else {
            validate(&all_parts[0].mesh)
        }]
    };

    let mut part_bindings: Vec<PartBinding> = Vec::with_capacity(all_parts.len());
    for (part_idx, (part, val_res)) in all_parts.iter().zip(validation_results).enumerate() {
        val_res?;

        if part_idx == 0 {
            part_bindings.push(PartBinding::BaseBody);
        } else if let Some(att_skin) = &part.skin {
            if att_skin.weights.len() != part.mesh.vertices.len() {
                return Err(invalid(format!(
                    "attachment '{}' skin weight count ({}) does not match vertex count ({})",
                    part.name,
                    att_skin.weights.len(),
                    part.mesh.vertices.len()
                )));
            }
            let mut remap = Vec::with_capacity(att_skin.bones.len());
            for bone in &att_skin.bones {
                let &base_idx = base_bone_map.get(&bone.name).ok_or_else(|| {
                    invalid(format!(
                        "attachment '{}' skin references bone '{}' missing from base skeleton",
                        part.name, bone.name
                    ))
                })?;
                remap.push(base_idx);
            }
            part_bindings.push(PartBinding::RemappedSkin(remap));
        } else if let Some(bone_name) = &part.rigid_bone_name {
            let &base_idx = base_bone_map.get(bone_name).ok_or_else(|| {
                invalid(format!(
                    "attachment '{}' rigid_bone_name '{}' not found in base skeleton",
                    part.name, bone_name
                ))
            })?;
            part_bindings.push(PartBinding::RigidBone(base_idx));
        } else {
            return Err(invalid(format!(
                "attachment '{}' must provide either skin or rigid_bone_name",
                part.name
            )));
        }
    }

    // Collect every used (part_idx, local_slot) in deterministic order and classify by AlphaMode.
    let mut opaque_sources: Vec<OpaqueAtlasSource<'_>> = Vec::new();
    let mut alpha_mask_sources: Vec<(usize, u32, Material, &EmbeddedTextures)> = Vec::new();
    let mut alpha_blend_sources: Vec<(usize, u32, Material, &EmbeddedTextures)> = Vec::new();

    for (part_idx, part) in all_parts.iter().enumerate() {
        let used_slots: BTreeSet<u32> = part.mesh.faces.values().map(|f| f.material).collect();
        for local_slot in used_slots {
            let mat = part
                .materials
                .get(&local_slot)
                .cloned()
                .unwrap_or_else(|| Material {
                    name: Some(format!("{}_slot_{local_slot}", sanitize_prefix(&part.name))),
                    ..Material::default()
                });
            match effective_alpha_mode(&mat) {
                AlphaMode::Opaque => {
                    opaque_sources.push(OpaqueAtlasSource {
                        part_idx,
                        local_slot,
                        material: mat,
                        textures: &part.embedded_textures,
                    });
                }
                AlphaMode::Mask => {
                    alpha_mask_sources.push((part_idx, local_slot, mat, &part.embedded_textures));
                }
                AlphaMode::Blend => {
                    alpha_blend_sources.push((part_idx, local_slot, mat, &part.embedded_textures));
                }
            }
        }
    }

    let any_opaque_textured = opaque_sources.iter().any(|s| {
        s.material
            .base_color_texture
            .as_ref()
            .is_some_and(|t| s.textures.contains_key(&t.uri))
            || s.material
                .metallic_roughness_texture
                .as_ref()
                .is_some_and(|t| s.textures.contains_key(&t.uri))
            || s.material
                .normal_texture
                .as_ref()
                .is_some_and(|t| s.textures.contains_key(&t.uri))
            || s.material
                .occlusion_texture
                .as_ref()
                .is_some_and(|t| s.textures.contains_key(&t.uri))
    });

    let should_atlas_opaque =
        options.atlas_opaque_materials && opaque_sources.len() >= 2 && any_opaque_textured;

    let prefix = sanitize_prefix(&options.name);
    let mut unified_materials: BTreeMap<u32, Material> = BTreeMap::new();
    let mut unified_textures: EmbeddedTextures = EmbeddedTextures::new();
    let mut slot_remap: BTreeMap<(usize, u32), u32> = BTreeMap::new();
    let mut uv_remap: BTreeMap<(usize, u32), UvTileRect> = BTreeMap::new();
    let mut next_slot: u32 = 0;

    // Helper to insert a standalone material & namespace colliding texture URIs deterministically.
    let insert_standalone_material =
        |part_idx: usize,
         local_slot: u32,
         mut mat: Material,
         src_textures: &EmbeddedTextures,
         next_slot: &mut u32,
         unified_materials: &mut BTreeMap<u32, Material>,
         unified_textures: &mut EmbeddedTextures,
         slot_remap: &mut BTreeMap<(usize, u32), u32>| {
            let mut remap_tex_ref = |tex_ref: &mut Option<TextureReference>| {
                if let Some(tr) = tex_ref
                    && let Some(bytes) = src_textures.get(&tr.uri)
                {
                    let target_uri = match unified_textures.get(&tr.uri) {
                        None => tr.uri.clone(),
                        Some(existing) if existing == bytes => tr.uri.clone(),
                        Some(_) => format!("p{part_idx}_s{local_slot}_{}", tr.uri),
                    };
                    unified_textures
                        .entry(target_uri.clone())
                        .or_insert_with(|| bytes.clone());
                    tr.uri = target_uri;
                }
            };
            remap_tex_ref(&mut mat.base_color_texture);
            remap_tex_ref(&mut mat.metallic_roughness_texture);
            remap_tex_ref(&mut mat.normal_texture);
            remap_tex_ref(&mut mat.occlusion_texture);

            let assigned = *next_slot;
            *next_slot += 1;
            unified_materials.insert(assigned, mat);
            slot_remap.insert((part_idx, local_slot), assigned);
        };

    // Overlap opaque PBR atlas baking with independent ragdoll capsule fitting.
    let (atlas_res, ragdoll_res) = std::thread::scope(|scope| {
        let h_ragdoll = options.include_ragdoll.then(|| {
            scope.spawn(|| {
                let ragdoll = character_skin::fit_ragdoll_capsules(
                    &body.mesh,
                    base_skin,
                    &character_skin::RagdollOptions::default(),
                )?;
                Ok::<Vec<PackRagdollCapsule>, ModelError>(
                    ragdoll
                        .capsules
                        .iter()
                        .map(PackRagdollCapsule::from_bone_capsule)
                        .collect(),
                )
            })
        });
        let atlas = if should_atlas_opaque {
            Some(bake_opaque_pbr_atlas(
                &prefix,
                options.atlas_resolution,
                &opaque_sources,
            ))
        } else {
            None
        };
        let ragdoll = match h_ragdoll {
            Some(h) => h.join().expect("ragdoll worker panicked"),
            None => Ok(Vec::new()),
        };
        (atlas, ragdoll)
    });

    let opaque_slots = if let Some(atlas) = atlas_res {
        let (atlas_mat, atlas_textures, tile_rects) = atlas?;
        let slot_id = next_slot;
        next_slot += 1;
        unified_materials.insert(slot_id, atlas_mat);
        for (uri, bytes) in atlas_textures {
            unified_textures.insert(uri, bytes);
        }
        for src in &opaque_sources {
            slot_remap.insert((src.part_idx, src.local_slot), slot_id);
        }
        uv_remap = tile_rects;
        1usize
    } else {
        for src in &opaque_sources {
            insert_standalone_material(
                src.part_idx,
                src.local_slot,
                src.material.clone(),
                src.textures,
                &mut next_slot,
                &mut unified_materials,
                &mut unified_textures,
                &mut slot_remap,
            );
        }
        opaque_sources.len()
    };

    let alpha_mask_slots = alpha_mask_sources.len();
    for (part_idx, local_slot, mat, src_tex) in alpha_mask_sources {
        insert_standalone_material(
            part_idx,
            local_slot,
            mat,
            src_tex,
            &mut next_slot,
            &mut unified_materials,
            &mut unified_textures,
            &mut slot_remap,
        );
    }

    for (part_idx, local_slot, mat, src_tex) in alpha_blend_sources {
        insert_standalone_material(
            part_idx,
            local_slot,
            mat,
            src_tex,
            &mut next_slot,
            &mut unified_materials,
            &mut unified_textures,
            &mut slot_remap,
        );
    }

    // Merge geometry, UVs, attributes, edge metadata, and unified skin weights.
    let mut combined_mesh = PolyMesh::default();
    let total_v_est: usize = all_parts.iter().map(|p| p.mesh.vertices.len()).sum();
    let mut combined_weights: Vec<Vec<Influence>> = Vec::with_capacity(total_v_est);
    let mut combined_edge_meta =
        crate::fast_hash::map_with_capacity::<[VertexId; 2], (f32, bool)>(total_v_est);
    let mut body_vertex_remap: Vec<u32> = Vec::with_capacity(body.mesh.vertices.len());
    let bone_count = base_skin.bones.len();

    for (part_idx, (part, binding_mode)) in all_parts.iter().zip(&part_bindings).enumerate() {
        let part_v_lookup = crate::fast_hash::VertexLookup::from_vertices(&part.mesh.vertices);
        let mut new_vids_by_ord: Vec<VertexId> = Vec::with_capacity(part.mesh.vertices.len());
        for (local_ord, &pos) in part.mesh.vertices.values().enumerate() {
            let new_ord = combined_weights.len();
            let new_vid = add_vertex(&mut combined_mesh, pos)?;
            new_vids_by_ord.push(new_vid);
            if part_idx == 0 {
                body_vertex_remap.push(new_ord as u32);
            }

            let infs = match binding_mode {
                PartBinding::BaseBody => {
                    normalize_influences(&base_skin.weights[local_ord], bone_count)?
                }
                PartBinding::RemappedSkin(bone_remap) => {
                    let att_skin = part.skin.as_ref().unwrap();
                    let remapped: Vec<Influence> = att_skin.weights[local_ord]
                        .iter()
                        .map(|inf| Influence {
                            bone: bone_remap[inf.bone as usize],
                            weight: inf.weight,
                        })
                        .collect();
                    normalize_influences(&remapped, bone_count)?
                }
                PartBinding::RigidBone(base_bone_idx) => {
                    vec![Influence {
                        bone: *base_bone_idx,
                        weight: 1.0,
                    }]
                }
            };
            combined_weights.push(infs);
        }

        for (&old_fid, face) in &part.mesh.faces {
            let new_verts: Vec<VertexId> = face
                .vertices
                .iter()
                .map(|&v| new_vids_by_ord[part_v_lookup.get(v).unwrap() as usize])
                .collect();
            let new_uvs: Vec<[f32; 2]> =
                if let Some(&rect) = uv_remap.get(&(part_idx, face.material)) {
                    face.corner_uvs.iter().map(|&uv| rect.remap(uv)).collect()
                } else {
                    face.corner_uvs.clone()
                };
            let new_mat = slot_remap[&(part_idx, face.material)];
            let new_fid = add_face(&mut combined_mesh, new_verts, new_uvs, new_mat)?;
            let dst_face = combined_mesh.faces.get_mut(&new_fid).unwrap();
            dst_face.quad_diagonal = face.quad_diagonal;
            dst_face.shading = face.shading;
            dst_face.hole_starts = face.hole_starts.clone();
            dst_face.hole_names = face.hole_names.clone();

            if let Some(cols) = part.mesh.game_attributes.colors.get(&old_fid) {
                combined_mesh
                    .game_attributes
                    .colors
                    .insert(new_fid, cols.clone());
            }
            if let Some(uv1) = part.mesh.game_attributes.uv1.get(&old_fid) {
                combined_mesh
                    .game_attributes
                    .uv1
                    .insert(new_fid, uv1.clone());
            }
        }

        for edge in part.mesh.edges.values() {
            if (edge.crease > 0.0 || edge.seam)
                && let (Some(oa), Some(ob)) = (
                    part_v_lookup.get(edge.vertices[0]),
                    part_v_lookup.get(edge.vertices[1]),
                )
            {
                combined_edge_meta.insert(
                    key([new_vids_by_ord[oa as usize], new_vids_by_ord[ob as usize]]),
                    (edge.crease, edge.seam),
                );
            }
        }
    }

    rebuild_edges(&mut combined_mesh)?;
    if !combined_edge_meta.is_empty() {
        for edge in combined_mesh.edges.values_mut() {
            if let Some(&(crease, seam)) = combined_edge_meta.get(&key(edge.vertices)) {
                edge.crease = crease;
                edge.seam = seam;
            }
        }
    }

    // Validate merged topology (and full geometric non-intersection when disallowed).
    let triangulation = if allow_self_intersections {
        crate::validation::validated_topology_triangulation(&combined_mesh)?
    } else {
        validate(&combined_mesh)?;
        triangulate(&combined_mesh)?
    };

    // Remap base body morph targets onto combined vertex ordinals (attachments receive 0 delta).
    let combined_morph_targets: Vec<MorphTarget> = base_skin
        .morph_targets
        .iter()
        .map(|target| MorphTarget {
            name: target.name.clone(),
            deltas: target
                .deltas
                .iter()
                .map(|d| character_skin::MorphDelta {
                    vertex: body_vertex_remap[d.vertex as usize],
                    offset: d.offset,
                })
                .collect(),
        })
        .collect();

    let export_opts = export::Options {
        materials: unified_materials.clone(),
        pivot: [0.0, 0.0, 0.0],
    };

    // Compute binding fingerprint, export validation, rest corner normals, and per-morph
    // dense offsets + corner normals in parallel via std::thread::scope!
    let v_count = combined_mesh.vertices.len();
    let (binding_res, export_val_res, rest_res, morph_results) = std::thread::scope(|scope| {
        let h_bind =
            scope.spawn(|| compute_binding_from_triangulation(&combined_mesh, 1, &triangulation));
        let h_val = scope.spawn(|| {
            export::validate_options(&combined_mesh, &export_opts)?;
            export::validate_embedded_textures(&combined_mesh, &export_opts, &unified_textures)
        });
        type MorphNormalData = (Vec<[f32; 3]>, Vec<[[f32; 3]; 3]>);
        let morph_handles: Vec<_> = combined_morph_targets
            .iter()
            .map(|target| {
                let mesh_ref = &combined_mesh;
                scope.spawn(move || -> Result<MorphNormalData, ModelError> {
                    let mut dense = vec![[0.0f32; 3]; v_count];
                    for d in &target.deltas {
                        let vi = d.vertex as usize;
                        if vi >= v_count {
                            return Err(invalid(format!(
                                "morph target '{}' vertex index {vi} out of bounds ({v_count})",
                                target.name
                            )));
                        }
                        dense[vi] = d.offset;
                    }
                    let mut morphed_mesh = mesh_ref.clone();
                    for ((_, dst), delta) in morphed_mesh.vertices.iter_mut().zip(&dense) {
                        dst[0] += delta[0];
                        dst[1] += delta[1];
                        dst[2] += delta[2];
                    }
                    let m_normals = shading::corner_normals(&morphed_mesh)?;
                    Ok((dense, m_normals))
                })
            })
            .collect();
        let rest_res = shading::corner_normals_with_face_triangles(&combined_mesh);
        let binding_res = h_bind.join().expect("binding fingerprint worker panicked");
        let export_val_res = h_val.join().expect("export validation worker panicked");
        let morph_results: Vec<_> = morph_handles
            .into_iter()
            .map(|h| h.join().expect("morph normal worker panicked"))
            .collect();
        (binding_res, export_val_res, rest_res, morph_results)
    });

    let combined_binding = binding_res?;
    export_val_res?;
    let ragdoll_capsules = ragdoll_res?;
    let (rest_normals, face_tris) = rest_res?;

    let mut morph_dense_offsets: Vec<Vec<[f32; 3]>> =
        Vec::with_capacity(combined_morph_targets.len());
    let mut morph_corner_normals: Vec<Vec<[[f32; 3]; 3]>> =
        Vec::with_capacity(combined_morph_targets.len());
    for (target, m_res) in combined_morph_targets.iter().zip(morph_results) {
        let (dense, m_normals) = m_res?;
        if m_normals.len() != rest_normals.len() {
            return Err(invalid(format!(
                "morph target '{}' normal count mismatch",
                target.name
            )));
        }
        morph_dense_offsets.push(dense);
        morph_corner_normals.push(m_normals);
    }

    let combined_skin = Definition {
        version: 1,
        binding: combined_binding,
        bones: base_skin.bones.clone(),
        weights: combined_weights,
        morph_targets: combined_morph_targets,
        clips: base_skin.clips.clone(),
    };

    let (glb_bytes, pack_asset, total_triangles) = build_composed_glb_and_pack_asset(
        &options.name,
        &combined_mesh,
        &combined_skin,
        &unified_materials,
        &unified_textures,
        ragdoll_capsules,
        options.sockets.clone(),
        rest_normals,
        face_tris,
        morph_dense_offsets,
        morph_corner_normals,
    )?;

    let draw_calls = unified_materials.len();
    let total_vertices = combined_mesh.vertices.len();

    Ok(ComposedCharacterResult {
        name: options.name.clone(),
        mesh: combined_mesh,
        skin: combined_skin,
        materials: unified_materials,
        embedded_textures: unified_textures,
        part_count: all_parts.len(),
        total_vertices,
        total_triangles,
        draw_calls,
        opaque_slots,
        alpha_mask_slots,
        allow_self_intersections,
        glb_bytes,
        pack_asset,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::character_skin::{
        AnimationPreset, AutoSkinOptions, CharacterAnimator, MorphPreset, RigPreset,
        WeightTransferOptions, add_or_replace_morph_target, auto_bind, preset_bones,
        procedural_clip, procedural_morph_target, transfer_skin_weights, verify_skinned_glb,
    };
    use crate::game::character_base::{
        CharacterArchetype, CharacterBaseOptions, GarmentShellOptions, build_character_base,
        extract_garment_shell,
    };
    use crate::game::character_hair::{
        HairGeometryMode, HairOptions, HairStyle, build_character_hair,
    };
    use crate::game::character_paint::{
        CharacterPaintPreset, CharacterPaintSpec, synthesize_character_pbr,
    };
    use crate::game::synth::{
        MaterialPreset, MaterialSynthOptions, apply_synthesized_maps_to_material,
        synthesize_pbr_material,
    };
    use crate::game::uv::{SmartUvOptions, smart_unwrap_and_pack};
    use crate::moldpack::{MOLDPAK_FLAG_EXTENDED_SKIN, MOLDPAK_FLAG_INDEXED, MoldPack};

    #[test]
    fn compose_heroic_ranger_with_tunic_helmet_and_alpha_hair_packs_to_two_draw_calls() {
        // 1. Build Heroic base character (res=20 for crisp anatomy & fast unit test).
        let base = build_character_base(&CharacterBaseOptions {
            archetype: CharacterArchetype::Heroic,
            resolution: 20,
            ..CharacterBaseOptions::default()
        })
        .unwrap();

        // Unwrap UV0 on body so character PBR paint & opaque atlas have clean non-overlapping UVs.
        let mut body_mesh = base.mesh.clone();
        let body_faces: Vec<FaceId> = body_mesh.faces.keys().copied().collect();
        smart_unwrap_and_pack(
            &mut body_mesh,
            &body_faces,
            &SmartUvOptions {
                angle_limit_deg: 50.0,
                margin: 0.02,
                texel_density: None,
                texture_size: 256,
            },
        )
        .unwrap();

        // Rig with 22-bone HeroBiped + smile morph + walk_cycle clip.
        let bones = preset_bones(&body_mesh, RigPreset::HeroBiped, None).unwrap();
        assert_eq!(bones.len(), 22);
        let mut body_skin = auto_bind(&body_mesh, 1, bones, &AutoSkinOptions::default())
            .unwrap()
            .definition;
        let smile = procedural_morph_target(&body_mesh, MorphPreset::Smile, "smile", 0.5).unwrap();
        add_or_replace_morph_target(&body_mesh, 1, &mut body_skin, smile).unwrap();
        let walk = procedural_clip(
            &body_skin,
            AnimationPreset::WalkCycle,
            1.2,
            0.35,
            Some("walk_cycle"),
        )
        .unwrap();
        body_skin.clips.push(walk);

        // Paint FrontierRanger multi-zone PBR on body.
        let body_paint = synthesize_character_pbr(
            &body_mesh,
            &CharacterPaintSpec {
                preset: CharacterPaintPreset::FrontierRanger,
                material_name: "ranger_body".into(),
                resolution: 128,
                role_faces: base.role_faces.clone(),
                ..CharacterPaintSpec::default()
            },
        )
        .unwrap();
        let mut body_materials = BTreeMap::new();
        body_materials.insert(0, body_paint.material);

        // 2. Zero-poke-through tunic extracted from torso faces + skin weight transfer.
        let torso_faces = base
            .role_faces
            .get("torso")
            .cloned()
            .expect("Heroic character must have torso role faces");
        let tunic_shell = extract_garment_shell(
            &body_mesh,
            &torso_faces,
            &GarmentShellOptions {
                ease: 0.016,
                thickness: 0.008,
                hem_flare: 0.012,
                smooth_iterations: 1,
            },
        )
        .unwrap();
        let mut tunic_mesh = tunic_shell.mesh;
        let tunic_face_ids: Vec<FaceId> = tunic_mesh.faces.keys().copied().collect();
        smart_unwrap_and_pack(
            &mut tunic_mesh,
            &tunic_face_ids,
            &SmartUvOptions {
                angle_limit_deg: 55.0,
                margin: 0.02,
                texel_density: None,
                texture_size: 128,
            },
        )
        .unwrap();
        let (tunic_skin, _) = transfer_skin_weights(
            &body_mesh,
            &body_skin,
            &tunic_mesh,
            1,
            &WeightTransferOptions::default(),
        )
        .unwrap();
        let tunic_maps = synthesize_pbr_material(
            &tunic_mesh,
            &MaterialSynthOptions {
                preset: MaterialPreset::PaintedMetal,
                resolution: 128,
                base_color: Some([0.18, 0.30, 0.16]),
                ..MaterialSynthOptions::default()
            },
        )
        .unwrap();
        let mut tunic_mat = Material {
            name: Some("ranger_tunic".into()),
            ..Material::default()
        };
        let mut tunic_tex = EmbeddedTextures::new();
        apply_synthesized_maps_to_material(
            &mut tunic_mat,
            "ranger_tunic",
            &tunic_maps,
            &mut tunic_tex,
        );
        let mut tunic_materials = BTreeMap::new();
        tunic_materials.insert(0, tunic_mat);

        // 3. Rigid metal helmet bound 100% to "head" bone.
        let head_bone_idx = body_skin
            .bones
            .iter()
            .position(|b| b.name == "head")
            .expect("HeroBiped must contain head bone");
        let mut head_world = [0.0f32; 3];
        {
            let mut cur = Some(head_bone_idx);
            while let Some(bi) = cur {
                for (dst, &src) in head_world
                    .iter_mut()
                    .zip(&body_skin.bones[bi].rest_local.translation)
                {
                    *dst += src;
                }
                cur = body_skin.bones[bi].parent.map(|p| p as usize);
            }
        }
        let (_, helmet_mesh) = plan_and_evaluate(
            &PolyMesh::default(),
            &Operation::Game(GameOperation::Create {
                surface: Surface::QuadSphere {
                    radii: [0.135, 0.145, 0.11],
                    divisions: 2,
                },
                origin: [head_world[0], head_world[1], head_world[2] + 0.075],
                material: 0,
            }),
        )
        .unwrap();
        let mut helmet_materials = BTreeMap::new();
        helmet_materials.insert(
            0,
            Material {
                name: Some("steel_helm".into()),
                base_color: [0.58, 0.60, 0.64, 1.0],
                metallic: 0.85,
                roughness: 0.30,
                ..Material::default()
            },
        );

        // 4. Surface-snapped AlphaCards hair bound rigidly to "head" with allow_self_intersections=true.
        let hair_asset = build_character_hair(
            &HairOptions {
                style: HairStyle::SweptBack,
                geometry_mode: HairGeometryMode::AlphaCards,
                head_center: [head_world[0], head_world[1], head_world[2] + 0.04],
                head_radius: 0.115,
                strand_count: 14,
                strand_length: 0.20,
                strand_width: 0.048,
                segments_per_strand: 5,
                texture_resolution: 64,
                ..HairOptions::default()
            },
            Some(&body_mesh),
        )
        .unwrap();
        assert!(hair_asset.is_alpha_masked);
        assert!(hair_asset.snapped_to_surface);
        let mut hair_materials = BTreeMap::new();
        hair_materials.insert(0, hair_asset.material.clone());

        // Build PackSockets from base character sockets.
        let bone_index_by_name: BTreeMap<&str, u32> = body_skin
            .bones
            .iter()
            .enumerate()
            .map(|(i, b)| (b.name.as_str(), i as u32))
            .collect();
        let pack_sockets: Vec<PackSocket> = base
            .sockets
            .iter()
            .filter_map(|s| {
                bone_index_by_name
                    .get(s.bone_name.as_str())
                    .map(|&bi| PackSocket {
                        name: s.name.clone(),
                        bone_index: bi,
                        bone_name: s.bone_name.clone(),
                        local_translation: [0.0, 0.0, 0.02],
                        local_rotation_quat: s.rotation_quat,
                    })
            })
            .collect();
        assert!(!pack_sockets.is_empty());

        let body_part = CharacterPartInput {
            name: "body".into(),
            mesh: body_mesh,
            skin: Some(body_skin),
            rigid_bone_name: None,
            materials: body_materials,
            embedded_textures: body_paint.embedded_textures,
            allow_self_intersections: false,
        };
        let attachments = vec![
            CharacterPartInput {
                name: "tunic".into(),
                mesh: tunic_mesh,
                skin: Some(tunic_skin),
                rigid_bone_name: None,
                materials: tunic_materials,
                embedded_textures: tunic_tex,
                allow_self_intersections: false,
            },
            CharacterPartInput {
                name: "helmet".into(),
                mesh: helmet_mesh,
                skin: None,
                rigid_bone_name: Some("head".into()),
                materials: helmet_materials,
                embedded_textures: EmbeddedTextures::new(),
                allow_self_intersections: false,
            },
            CharacterPartInput {
                name: "hair".into(),
                mesh: hair_asset.mesh,
                skin: None,
                rigid_bone_name: Some("head".into()),
                materials: hair_materials,
                embedded_textures: hair_asset.embedded_textures,
                allow_self_intersections: true,
            },
        ];

        let t0 = std::time::Instant::now();
        let res = compose_skinned_character(
            &body_part,
            &attachments,
            &ComposeCharacterOptions {
                name: "frontier_ranger_hero".into(),
                atlas_opaque_materials: true,
                atlas_resolution: 256,
                include_ragdoll: true,
                sockets: pack_sockets.clone(),
            },
        )
        .unwrap();
        let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
        eprintln!(
            "[character_compose ranger] parts={} verts={} tris={} draw_calls={} (opaque={} mask={}) glb={}B time={:.2}ms",
            res.part_count,
            res.total_vertices,
            res.total_triangles,
            res.draw_calls,
            res.opaque_slots,
            res.alpha_mask_slots,
            res.glb_bytes.len(),
            elapsed_ms
        );

        // Verify draw call collapse: 3 opaque parts -> 1 opaque atlas slot + 1 alpha-mask hair slot = 2 draw calls!
        assert_eq!(res.part_count, 4);
        assert_eq!(res.opaque_slots, 1, "expected 1 atlased opaque slot");
        assert_eq!(res.alpha_mask_slots, 1, "expected 1 alpha-mask hair slot");
        assert_eq!(res.draw_calls, 2, "expected exactly 2 draw calls");
        assert!(res.allow_self_intersections);

        // Verify GLB parses cleanly with verify_skinned_glb and full JSON/BIN/PNG audit!
        let skin_summary = verify_skinned_glb(&res.glb_bytes).unwrap();
        assert_eq!(skin_summary.joint_count, 22);
        assert_eq!(skin_summary.primitive_count, 2);
        assert_eq!(skin_summary.animation_count, 1);

        let json_len = u32::from_le_bytes(res.glb_bytes[12..16].try_into().unwrap()) as usize;
        let doc: Value = serde_json::from_slice(&res.glb_bytes[20..20 + json_len]).unwrap();
        let bin_start = 28 + json_len;
        let bin_chunk = &res.glb_bytes[bin_start..];
        assert_eq!(doc["asset"]["version"], json!("2.0"));
        assert_eq!(doc["skins"].as_array().unwrap().len(), 1);
        assert_eq!(doc["skins"][0]["joints"].as_array().unwrap().len(), 22);
        assert_eq!(doc["animations"].as_array().unwrap().len(), 1);
        assert_eq!(doc["meshes"][0]["extras"]["targetNames"], json!(["smile"]));
        let prims = doc["meshes"][0]["primitives"].as_array().unwrap();
        assert_eq!(prims.len(), 2);
        for p in prims {
            assert_eq!(p["targets"].as_array().unwrap().len(), 1);
        }
        let views = doc["bufferViews"].as_array().unwrap();
        let images = doc["images"].as_array().unwrap();
        assert!(images.len() >= 4, "expected embedded atlas + hair PNGs");
        for img in images {
            assert!(
                img.get("uri").is_none(),
                "composed GLB must have 0 external URIs, found {img}"
            );
            assert_eq!(img["mimeType"], json!("image/png"));
            let view_idx = img["bufferView"].as_u64().unwrap() as usize;
            let off = views[view_idx]["byteOffset"].as_u64().unwrap() as usize;
            let len = views[view_idx]["byteLength"].as_u64().unwrap() as usize;
            let decoded = decode_png_to_rgba(&bin_chunk[off..off + len]).unwrap();
            assert!(decoded.width > 0 && decoded.height > 0);
        }
        let mats = doc["materials"].as_array().unwrap();
        assert_eq!(mats.len(), 2);
        assert_eq!(mats[0]["alphaMode"], json!("OPAQUE"));
        assert_eq!(mats[1]["alphaMode"], json!("MASK"));
        assert_eq!(mats[1]["doubleSided"], json!(true));

        // Verify MOLDPAK1 roundtrip with flags == 3 (INDEXED | EXTENDED_SKIN), 22 ragdoll capsules, sockets, and runtime animator!
        let pack = MoldPack {
            assets: vec![res.pack_asset.clone()],
            scenes: Vec::new(),
        };
        let pak_bytes = pack.to_bytes().unwrap();
        let header = MoldPack::verify_checksum(&pak_bytes).unwrap();
        assert_eq!(
            header.flags,
            MOLDPAK_FLAG_INDEXED | MOLDPAK_FLAG_EXTENDED_SKIN
        );
        assert_eq!(header.flags, 3);

        let loaded = MoldPack::load_asset_by_name(&pak_bytes, "frontier_ranger_hero").unwrap();
        assert_eq!(loaded, res.pack_asset);
        let loaded_skin = loaded.skin.expect("PackAsset must contain PackSkin");
        assert_eq!(loaded_skin.bones.len(), 22);
        assert_eq!(loaded_skin.morph_targets.len(), 1);
        assert_eq!(loaded_skin.clips.len(), 1);
        assert_eq!(loaded_skin.ragdoll_capsules.len(), 22);
        assert_eq!(loaded_skin.sockets.len(), pack_sockets.len());

        // Verify the composed PackSkin drives CharacterAnimator cleanly!
        let mut anim = CharacterAnimator::from_pack_skin(loaded_skin).unwrap();
        anim.play_clip("walk_cycle", true).unwrap();
        anim.set_morph_weight("smile", 0.75).unwrap();
        anim.tick(0.3);
        anim.evaluate();
        assert_eq!(anim.skin_matrices().len(), 22);
        assert_eq!(anim.ragdoll_world_capsules().len(), 22);
    }

    #[test]
    fn compose_rejects_missing_bone_and_missing_body_skin() {
        let (_, box_mesh) = plan_and_evaluate(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box {
                size: [0.5, 0.5, 1.5],
            }),
        )
        .unwrap();
        let no_skin_body = CharacterPartInput {
            name: "body".into(),
            mesh: box_mesh.clone(),
            skin: None,
            rigid_bone_name: None,
            materials: BTreeMap::new(),
            embedded_textures: EmbeddedTextures::new(),
            allow_self_intersections: false,
        };
        assert!(
            compose_skinned_character(&no_skin_body, &[], &ComposeCharacterOptions::default())
                .is_err()
        );

        let bones = preset_bones(&box_mesh, RigPreset::SpineChain, Some(3)).unwrap();
        let skin = auto_bind(&box_mesh, 1, bones, &AutoSkinOptions::default())
            .unwrap()
            .definition;
        let body = CharacterPartInput {
            name: "body".into(),
            mesh: box_mesh.clone(),
            skin: Some(skin),
            rigid_bone_name: None,
            materials: BTreeMap::new(),
            embedded_textures: EmbeddedTextures::new(),
            allow_self_intersections: false,
        };
        let bad_att = CharacterPartInput {
            name: "hat".into(),
            mesh: box_mesh,
            skin: None,
            rigid_bone_name: Some("nonexistent_bone".into()),
            materials: BTreeMap::new(),
            embedded_textures: EmbeddedTextures::new(),
            allow_self_intersections: false,
        };
        let err = compose_skinned_character(&body, &[bad_att], &ComposeCharacterOptions::default())
            .expect_err("unknown rigid bone name must fail");
        assert!(format!("{err}").contains("nonexistent_bone"));
    }
}
