//! Zero-parse little-endian `MOLDPAK1` binary asset & scene container format.
//!
//! Stores GPU-ready deduplicated mesh buffers (LODs, vertex colors, submeshes),
//! convex collision proxies, PBR materials, embedded PNG textures, skinning
//! skeletons/weights/morph targets/clips, and instanced scenes with a 32-byte
//! header protected by a deterministic FNV-1a64 payload checksum.

use crate::assembly::Frame;
use crate::character_skin::{self, Clip, Definition, Pose, PoseKey};
use crate::game::export::{AlphaMode, Material, TextureReference};
use crate::{FaceId, ModelError, PolyMesh, VertexId, invalid};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const MOLDPAK_MAGIC: &[u8; 8] = b"MOLDPAK1";
pub const MOLDPAK_VERSION: u32 = 1;
pub const MOLDPAK_HEADER_BYTES: usize = 32;

const FNV1A64_OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
const FNV1A64_PRIME: u64 = 0x0000_0100_0000_01b3;

const MAX_ASSETS: usize = 4_096;
const MAX_SCENES: usize = 1_024;
const MAX_STRING_BYTES: usize = 65_536;
const MAX_MATERIALS: usize = 4_096;
const MAX_TEXTURES: usize = 4_096;
const MAX_TEXTURE_BYTES: usize = 64 * 1024 * 1024;
const MAX_LODS: usize = 64;
const MAX_COLLIDERS: usize = 1_024;
const MAX_VERTICES: usize = 4_000_000;
const MAX_INDICES: usize = 12_000_000;
const MAX_SUBMESHES: usize = 4_096;
const MAX_BONES: usize = 1_024;
const MAX_MORPH_TARGETS: usize = 256;
const MAX_CLIPS: usize = 256;
const MAX_CLIP_KEYS: usize = 16_384;
const MAX_SCENE_INSTANCES: usize = 1_000_000;

const MIN_ASSET_BYTES: usize = 21;
const MIN_SCENE_BYTES: usize = 32;
const MIN_MATERIAL_BYTES: usize = 49;
const MIN_TEXTURE_BYTES: usize = 8;
const MIN_MESH_BYTES: usize = 68;
const MIN_COLLIDER_BYTES: usize = 44;
const MIN_BONE_BYTES: usize = 121;
const MIN_MORPH_TARGET_BYTES: usize = 12;
const MIN_CLIP_BYTES: usize = 8;
const MIN_CLIP_KEY_BYTES: usize = 12;
const MIN_FRAME_BYTES: usize = 48;
const MIN_MORPH_WEIGHT_BYTES: usize = 8;
const MIN_SCENE_INSTANCE_BYTES: usize = 116;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MoldPackHeader {
    pub version: u32,
    pub flags: u32,
    pub asset_count: u32,
    pub scene_count: u32,
    pub content_hash: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackSubMesh {
    pub material_index: u32,
    pub material_slot: u32,
    pub index_offset: u32,
    pub index_count: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PackMesh {
    pub name: String,
    pub lod_level: u32,
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
    pub tangents: Vec<[f32; 4]>,
    pub colors: Vec<[f32; 4]>, // empty if uncolored, else aligned 1:1 with positions
    pub indices: Vec<u32>,
    pub submeshes: Vec<PackSubMesh>,
    pub bounds: ([f32; 3], [f32; 3]),
    pub max_distance_error: f32,
    pub max_normal_error_deg: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PackCollider {
    pub name: String,
    pub kind: String,
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub indices: Vec<u32>,
    pub bounds: ([f32; 3], [f32; 3]),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PackTexture {
    pub uri: String,
    pub png_bytes: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PackBone {
    pub index: u32,
    pub name: String,
    pub parent: Option<u32>,
    pub rest_translation: [f32; 3],
    pub rest_rotation: [[f32; 3]; 3],
    pub inverse_bind_matrix: [f32; 16],
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PackMorphTarget {
    pub name: String,
    pub position_deltas: Vec<[f32; 3]>,
    pub normal_deltas: Vec<[f32; 3]>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PackSkin {
    pub bones: Vec<PackBone>,
    pub joints: Vec<[u16; 4]>,
    pub weights: Vec<[f32; 4]>,
    pub morph_targets: Vec<PackMorphTarget>,
    pub clips: Vec<crate::character_skin::Clip>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PackAsset {
    pub name: String,
    pub materials: Vec<crate::game::export::Material>,
    pub textures: Vec<PackTexture>,
    pub lods: Vec<PackMesh>,
    pub colliders: Vec<PackCollider>,
    pub skin: Option<PackSkin>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PackSceneInstance {
    pub name: String,
    pub prototype: String,
    pub layer: String,
    pub translation: [f32; 3],
    pub rotation_quat: [f32; 4],
    pub scale: [f32; 3],
    pub matrix: [f32; 16],
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PackScene {
    pub name: String,
    pub bounds: ([f32; 3], [f32; 3]),
    pub instances: Vec<PackSceneInstance>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MoldPack {
    pub assets: Vec<PackAsset>,
    pub scenes: Vec<PackScene>,
}

#[inline]
fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut hash = FNV1A64_OFFSET_BASIS;
    for &b in bytes {
        hash = (hash ^ u64::from(b)).wrapping_mul(FNV1A64_PRIME);
    }
    hash
}

fn check_len(len: usize, max: usize, label: &str) -> Result<u32, ModelError> {
    if len > max {
        return Err(invalid(format!(
            "MOLDPAK1 {label} count {len} exceeds maximum {max}"
        )));
    }
    u32::try_from(len).map_err(|_| invalid(format!("MOLDPAK1 {label} count {len} exceeds u32")))
}

#[inline]
fn write_u8(out: &mut Vec<u8>, value: u8) {
    out.push(value);
}

#[inline]
fn write_u16(out: &mut Vec<u8>, value: u16) {
    out.extend_from_slice(&value.to_le_bytes());
}

#[inline]
fn write_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

#[inline]
fn write_f32(out: &mut Vec<u8>, value: f32) {
    out.extend_from_slice(&value.to_bits().to_le_bytes());
}

#[inline]
fn write_f32_array<const N: usize>(out: &mut Vec<u8>, values: &[f32; N]) {
    for &v in values {
        write_f32(out, v);
    }
}

#[inline]
fn write_mat3(out: &mut Vec<u8>, mat: &[[f32; 3]; 3]) {
    for row in mat {
        write_f32_array(out, row);
    }
}

#[inline]
fn write_bounds(out: &mut Vec<u8>, bounds: &([f32; 3], [f32; 3])) {
    write_f32_array(out, &bounds.0);
    write_f32_array(out, &bounds.1);
}

fn write_len(out: &mut Vec<u8>, len: usize, max: usize, label: &str) -> Result<(), ModelError> {
    let count = check_len(len, max, label)?;
    write_u32(out, count);
    Ok(())
}

fn write_str(out: &mut Vec<u8>, s: &str, label: &str) -> Result<(), ModelError> {
    let bytes = s.as_bytes();
    write_len(out, bytes.len(), MAX_STRING_BYTES, label)?;
    out.extend_from_slice(bytes);
    Ok(())
}

fn write_opt_str(out: &mut Vec<u8>, value: Option<&str>, label: &str) -> Result<(), ModelError> {
    match value {
        None => write_u8(out, 0),
        Some(s) => {
            write_u8(out, 1);
            write_str(out, s, label)?;
        }
    }
    Ok(())
}

fn write_opt_f32(out: &mut Vec<u8>, value: Option<f32>) {
    match value {
        None => write_u8(out, 0),
        Some(v) => {
            write_u8(out, 1);
            write_f32(out, v);
        }
    }
}

fn write_opt_u32(out: &mut Vec<u8>, value: Option<u32>) {
    match value {
        None => write_u8(out, 0),
        Some(v) => {
            write_u8(out, 1);
            write_u32(out, v);
        }
    }
}

fn write_opt_tex_ref(
    out: &mut Vec<u8>,
    tex: Option<&TextureReference>,
    label: &str,
) -> Result<(), ModelError> {
    match tex {
        None => write_u8(out, 0),
        Some(t) => {
            write_u8(out, 1);
            write_str(out, &t.uri, label)?;
            write_u32(out, t.tex_coord);
        }
    }
    Ok(())
}

fn write_material(out: &mut Vec<u8>, mat: &Material) -> Result<(), ModelError> {
    write_opt_str(out, mat.name.as_deref(), "material name")?;
    write_f32_array(out, &mat.base_color);
    write_f32(out, mat.metallic);
    write_f32(out, mat.roughness);
    write_u8(out, u8::from(mat.double_sided));
    let alpha_tag = match mat.alpha_mode {
        None => 0u8,
        Some(AlphaMode::Opaque) => 1u8,
        Some(AlphaMode::Mask) => 2u8,
        Some(AlphaMode::Blend) => 3u8,
    };
    write_u8(out, alpha_tag);
    write_f32(out, mat.alpha_cutoff);
    write_f32_array(out, &mat.emissive_factor);
    write_opt_f32(out, mat.normal_scale);
    write_opt_f32(out, mat.occlusion_strength);
    write_opt_tex_ref(
        out,
        mat.base_color_texture.as_ref(),
        "base_color_texture uri",
    )?;
    write_opt_tex_ref(
        out,
        mat.metallic_roughness_texture.as_ref(),
        "metallic_roughness_texture uri",
    )?;
    write_opt_tex_ref(out, mat.normal_texture.as_ref(), "normal_texture uri")?;
    write_opt_tex_ref(out, mat.occlusion_texture.as_ref(), "occlusion_texture uri")?;
    Ok(())
}

fn write_mesh(out: &mut Vec<u8>, mesh: &PackMesh) -> Result<(), ModelError> {
    write_str(out, &mesh.name, "mesh name")?;
    write_u32(out, mesh.lod_level);

    write_len(out, mesh.positions.len(), MAX_VERTICES, "mesh positions")?;
    for p in &mesh.positions {
        write_f32_array(out, p);
    }

    write_len(out, mesh.normals.len(), MAX_VERTICES, "mesh normals")?;
    for n in &mesh.normals {
        write_f32_array(out, n);
    }

    write_len(out, mesh.uvs.len(), MAX_VERTICES, "mesh uvs")?;
    for uv in &mesh.uvs {
        write_f32_array(out, uv);
    }

    write_len(out, mesh.tangents.len(), MAX_VERTICES, "mesh tangents")?;
    for t in &mesh.tangents {
        write_f32_array(out, t);
    }

    write_len(out, mesh.colors.len(), MAX_VERTICES, "mesh colors")?;
    for c in &mesh.colors {
        write_f32_array(out, c);
    }

    write_len(out, mesh.indices.len(), MAX_INDICES, "mesh indices")?;
    for &idx in &mesh.indices {
        write_u32(out, idx);
    }

    write_len(out, mesh.submeshes.len(), MAX_SUBMESHES, "mesh submeshes")?;
    for sub in &mesh.submeshes {
        write_u32(out, sub.material_index);
        write_u32(out, sub.material_slot);
        write_u32(out, sub.index_offset);
        write_u32(out, sub.index_count);
    }

    write_bounds(out, &mesh.bounds);
    write_f32(out, mesh.max_distance_error);
    write_f32(out, mesh.max_normal_error_deg);
    Ok(())
}

fn write_collider(out: &mut Vec<u8>, collider: &PackCollider) -> Result<(), ModelError> {
    write_str(out, &collider.name, "collider name")?;
    write_str(out, &collider.kind, "collider kind")?;

    write_len(
        out,
        collider.positions.len(),
        MAX_VERTICES,
        "collider positions",
    )?;
    for p in &collider.positions {
        write_f32_array(out, p);
    }

    write_len(
        out,
        collider.normals.len(),
        MAX_VERTICES,
        "collider normals",
    )?;
    for n in &collider.normals {
        write_f32_array(out, n);
    }

    write_len(out, collider.indices.len(), MAX_INDICES, "collider indices")?;
    for &idx in &collider.indices {
        write_u32(out, idx);
    }

    write_bounds(out, &collider.bounds);
    Ok(())
}

fn write_clip(out: &mut Vec<u8>, clip: &Clip) -> Result<(), ModelError> {
    write_str(out, &clip.name, "clip name")?;
    write_len(out, clip.keys.len(), MAX_CLIP_KEYS, "clip keys")?;
    for key in &clip.keys {
        write_f32(out, key.time);
        write_len(
            out,
            key.pose.local_transforms.len(),
            MAX_BONES,
            "clip local_transforms",
        )?;
        for frame in &key.pose.local_transforms {
            write_f32_array(out, &frame.translation);
            write_mat3(out, &frame.rotation);
        }
        // `morph_weights` is a `BTreeMap<String, f32>`, iterating in deterministic sorted order.
        write_len(
            out,
            key.pose.morph_weights.len(),
            MAX_MORPH_TARGETS,
            "clip morph_weights",
        )?;
        for (morph_name, &weight) in &key.pose.morph_weights {
            write_str(out, morph_name, "clip morph_weight name")?;
            write_f32(out, weight);
        }
    }
    Ok(())
}

fn write_skin(out: &mut Vec<u8>, skin: &PackSkin) -> Result<(), ModelError> {
    write_len(out, skin.bones.len(), MAX_BONES, "skin bones")?;
    for bone in &skin.bones {
        write_u32(out, bone.index);
        write_str(out, &bone.name, "bone name")?;
        write_opt_u32(out, bone.parent);
        write_f32_array(out, &bone.rest_translation);
        write_mat3(out, &bone.rest_rotation);
        write_f32_array(out, &bone.inverse_bind_matrix);
    }

    write_len(out, skin.joints.len(), MAX_VERTICES, "skin joints")?;
    for joints in &skin.joints {
        for &j in joints {
            write_u16(out, j);
        }
    }

    write_len(out, skin.weights.len(), MAX_VERTICES, "skin weights")?;
    for w in &skin.weights {
        write_f32_array(out, w);
    }

    write_len(
        out,
        skin.morph_targets.len(),
        MAX_MORPH_TARGETS,
        "skin morph_targets",
    )?;
    for target in &skin.morph_targets {
        write_str(out, &target.name, "morph target name")?;
        write_len(
            out,
            target.position_deltas.len(),
            MAX_VERTICES,
            "morph position_deltas",
        )?;
        for d in &target.position_deltas {
            write_f32_array(out, d);
        }
        write_len(
            out,
            target.normal_deltas.len(),
            MAX_VERTICES,
            "morph normal_deltas",
        )?;
        for d in &target.normal_deltas {
            write_f32_array(out, d);
        }
    }

    write_len(out, skin.clips.len(), MAX_CLIPS, "skin clips")?;
    for clip in &skin.clips {
        write_clip(out, clip)?;
    }
    Ok(())
}

fn write_asset(out: &mut Vec<u8>, asset: &PackAsset) -> Result<(), ModelError> {
    write_str(out, &asset.name, "asset name")?;

    write_len(out, asset.materials.len(), MAX_MATERIALS, "asset materials")?;
    for mat in &asset.materials {
        write_material(out, mat)?;
    }

    write_len(out, asset.textures.len(), MAX_TEXTURES, "asset textures")?;
    for tex in &asset.textures {
        write_str(out, &tex.uri, "texture uri")?;
        write_len(
            out,
            tex.png_bytes.len(),
            MAX_TEXTURE_BYTES,
            "texture png_bytes",
        )?;
        out.extend_from_slice(&tex.png_bytes);
    }

    write_len(out, asset.lods.len(), MAX_LODS, "asset lods")?;
    for lod in &asset.lods {
        write_mesh(out, lod)?;
    }

    write_len(out, asset.colliders.len(), MAX_COLLIDERS, "asset colliders")?;
    for collider in &asset.colliders {
        write_collider(out, collider)?;
    }

    match &asset.skin {
        None => write_u8(out, 0),
        Some(skin) => {
            write_u8(out, 1);
            write_skin(out, skin)?;
        }
    }
    Ok(())
}

fn write_scene(out: &mut Vec<u8>, scene: &PackScene) -> Result<(), ModelError> {
    write_str(out, &scene.name, "scene name")?;
    write_bounds(out, &scene.bounds);
    write_len(
        out,
        scene.instances.len(),
        MAX_SCENE_INSTANCES,
        "scene instances",
    )?;
    for inst in &scene.instances {
        write_str(out, &inst.name, "instance name")?;
        write_str(out, &inst.prototype, "instance prototype")?;
        write_str(out, &inst.layer, "instance layer")?;
        write_f32_array(out, &inst.translation);
        write_f32_array(out, &inst.rotation_quat);
        write_f32_array(out, &inst.scale);
        write_f32_array(out, &inst.matrix);
    }
    Ok(())
}

struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn new(data: &'a [u8], start: usize) -> Self {
        Self { data, pos: start }
    }

    #[inline]
    fn remaining(&self) -> usize {
        self.data.len().saturating_sub(self.pos)
    }

    #[inline]
    fn read_bytes(&mut self, len: usize) -> Result<&'a [u8], ModelError> {
        let end = self
            .pos
            .checked_add(len)
            .filter(|&e| e <= self.data.len())
            .ok_or_else(|| invalid("unexpected end of MOLDPAK1 buffer"))?;
        let slice = &self.data[self.pos..end];
        self.pos = end;
        Ok(slice)
    }

    #[inline]
    fn read_u8(&mut self) -> Result<u8, ModelError> {
        Ok(self.read_bytes(1)?[0])
    }

    #[inline]
    fn read_u16(&mut self) -> Result<u16, ModelError> {
        let b = self.read_bytes(2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }

    #[inline]
    fn read_u32(&mut self) -> Result<u32, ModelError> {
        let b = self.read_bytes(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    #[inline]
    fn read_f32(&mut self) -> Result<f32, ModelError> {
        Ok(f32::from_bits(self.read_u32()?))
    }

    #[inline]
    fn read_bool(&mut self, label: &str) -> Result<bool, ModelError> {
        match self.read_u8()? {
            0 => Ok(false),
            1 => Ok(true),
            other => Err(invalid(format!("invalid MOLDPAK1 {label} flag: {other}"))),
        }
    }

    fn read_f32_array<const N: usize>(&mut self) -> Result<[f32; N], ModelError> {
        let bytes = self.read_bytes(N * 4)?;
        let mut out = [0.0_f32; N];
        for (dst, chunk) in out.iter_mut().zip(bytes.as_chunks::<4>().0) {
            *dst = f32::from_bits(u32::from_le_bytes(*chunk));
        }
        Ok(out)
    }

    fn read_mat3(&mut self) -> Result<[[f32; 3]; 3], ModelError> {
        Ok([
            self.read_f32_array::<3>()?,
            self.read_f32_array::<3>()?,
            self.read_f32_array::<3>()?,
        ])
    }

    fn read_bounds(&mut self) -> Result<([f32; 3], [f32; 3]), ModelError> {
        let lo = self.read_f32_array::<3>()?;
        let hi = self.read_f32_array::<3>()?;
        Ok((lo, hi))
    }

    fn check_count(
        &self,
        count: usize,
        max_count: usize,
        min_item_bytes: usize,
        label: &str,
    ) -> Result<usize, ModelError> {
        if count > max_count {
            return Err(invalid(format!(
                "MOLDPAK1 {label} count {count} exceeds maximum {max_count}"
            )));
        }
        let min_bytes = count
            .checked_mul(min_item_bytes)
            .ok_or_else(|| invalid(format!("MOLDPAK1 {label} byte size overflow")))?;
        if min_bytes > self.remaining() {
            return Err(invalid(format!(
                "MOLDPAK1 {label} count {count} exceeds remaining payload bytes ({})",
                self.remaining()
            )));
        }
        Ok(count)
    }

    fn read_count(
        &mut self,
        max_count: usize,
        min_item_bytes: usize,
        label: &str,
    ) -> Result<usize, ModelError> {
        let raw = self.read_u32()? as usize;
        self.check_count(raw, max_count, min_item_bytes, label)
    }

    fn read_str(&mut self, label: &str) -> Result<String, ModelError> {
        let len = self.read_count(MAX_STRING_BYTES, 1, label)?;
        let bytes = self.read_bytes(len)?;
        let s = std::str::from_utf8(bytes)
            .map_err(|_| invalid(format!("invalid UTF-8 in MOLDPAK1 {label}")))?;
        Ok(s.to_owned())
    }

    fn read_opt_str(&mut self, label: &str) -> Result<Option<String>, ModelError> {
        if self.read_bool(label)? {
            Ok(Some(self.read_str(label)?))
        } else {
            Ok(None)
        }
    }

    fn read_opt_f32(&mut self, label: &str) -> Result<Option<f32>, ModelError> {
        if self.read_bool(label)? {
            Ok(Some(self.read_f32()?))
        } else {
            Ok(None)
        }
    }

    fn read_opt_u32(&mut self, label: &str) -> Result<Option<u32>, ModelError> {
        if self.read_bool(label)? {
            Ok(Some(self.read_u32()?))
        } else {
            Ok(None)
        }
    }

    fn read_opt_tex_ref(&mut self, label: &str) -> Result<Option<TextureReference>, ModelError> {
        if self.read_bool(label)? {
            let uri = self.read_str(label)?;
            let tex_coord = self.read_u32()?;
            Ok(Some(TextureReference { uri, tex_coord }))
        } else {
            Ok(None)
        }
    }

    fn read_material(&mut self) -> Result<Material, ModelError> {
        let name = self.read_opt_str("material name")?;
        let base_color = self.read_f32_array::<4>()?;
        let metallic = self.read_f32()?;
        let roughness = self.read_f32()?;
        let double_sided = self.read_bool("material double_sided")?;
        let alpha_mode = match self.read_u8()? {
            0 => None,
            1 => Some(AlphaMode::Opaque),
            2 => Some(AlphaMode::Mask),
            3 => Some(AlphaMode::Blend),
            other => {
                return Err(invalid(format!(
                    "invalid MOLDPAK1 material alpha_mode tag: {other}"
                )));
            }
        };
        let alpha_cutoff = self.read_f32()?;
        let emissive_factor = self.read_f32_array::<3>()?;
        let normal_scale = self.read_opt_f32("material normal_scale")?;
        let occlusion_strength = self.read_opt_f32("material occlusion_strength")?;
        let base_color_texture = self.read_opt_tex_ref("base_color_texture")?;
        let metallic_roughness_texture = self.read_opt_tex_ref("metallic_roughness_texture")?;
        let normal_texture = self.read_opt_tex_ref("normal_texture")?;
        let occlusion_texture = self.read_opt_tex_ref("occlusion_texture")?;

        Ok(Material {
            base_color,
            metallic,
            roughness,
            double_sided,
            alpha_mode,
            alpha_cutoff,
            base_color_texture,
            metallic_roughness_texture,
            normal_texture,
            name,
            emissive_factor,
            normal_scale,
            occlusion_texture,
            occlusion_strength,
        })
    }

    fn read_f32_vec<const N: usize>(
        &mut self,
        max_count: usize,
        label: &str,
    ) -> Result<Vec<[f32; N]>, ModelError> {
        let count = self.read_count(max_count, N * 4, label)?;
        let mut out = Vec::with_capacity(count);
        for _ in 0..count {
            out.push(self.read_f32_array::<N>()?);
        }
        Ok(out)
    }

    fn read_u32_vec(&mut self, max_count: usize, label: &str) -> Result<Vec<u32>, ModelError> {
        let count = self.read_count(max_count, 4, label)?;
        let bytes = self.read_bytes(count * 4)?;
        let mut out = Vec::with_capacity(count);
        for chunk in bytes.as_chunks::<4>().0 {
            out.push(u32::from_le_bytes(*chunk));
        }
        Ok(out)
    }

    fn read_mesh(&mut self) -> Result<PackMesh, ModelError> {
        let name = self.read_str("mesh name")?;
        let lod_level = self.read_u32()?;
        let positions = self.read_f32_vec::<3>(MAX_VERTICES, "mesh positions")?;
        let normals = self.read_f32_vec::<3>(MAX_VERTICES, "mesh normals")?;
        let uvs = self.read_f32_vec::<2>(MAX_VERTICES, "mesh uvs")?;
        let tangents = self.read_f32_vec::<4>(MAX_VERTICES, "mesh tangents")?;
        let colors = self.read_f32_vec::<4>(MAX_VERTICES, "mesh colors")?;
        let indices = self.read_u32_vec(MAX_INDICES, "mesh indices")?;

        let submesh_count = self.read_count(MAX_SUBMESHES, 16, "mesh submeshes")?;
        let mut submeshes = Vec::with_capacity(submesh_count);
        for _ in 0..submesh_count {
            submeshes.push(PackSubMesh {
                material_index: self.read_u32()?,
                material_slot: self.read_u32()?,
                index_offset: self.read_u32()?,
                index_count: self.read_u32()?,
            });
        }

        let bounds = self.read_bounds()?;
        let max_distance_error = self.read_f32()?;
        let max_normal_error_deg = self.read_f32()?;

        Ok(PackMesh {
            name,
            lod_level,
            positions,
            normals,
            uvs,
            tangents,
            colors,
            indices,
            submeshes,
            bounds,
            max_distance_error,
            max_normal_error_deg,
        })
    }

    fn read_collider(&mut self) -> Result<PackCollider, ModelError> {
        let name = self.read_str("collider name")?;
        let kind = self.read_str("collider kind")?;
        let positions = self.read_f32_vec::<3>(MAX_VERTICES, "collider positions")?;
        let normals = self.read_f32_vec::<3>(MAX_VERTICES, "collider normals")?;
        let indices = self.read_u32_vec(MAX_INDICES, "collider indices")?;
        let bounds = self.read_bounds()?;
        Ok(PackCollider {
            name,
            kind,
            positions,
            normals,
            indices,
            bounds,
        })
    }

    fn read_clip(&mut self) -> Result<Clip, ModelError> {
        let name = self.read_str("clip name")?;
        let key_count = self.read_count(MAX_CLIP_KEYS, MIN_CLIP_KEY_BYTES, "clip keys")?;
        let mut keys = Vec::with_capacity(key_count);
        for _ in 0..key_count {
            let time = self.read_f32()?;
            let transform_count =
                self.read_count(MAX_BONES, MIN_FRAME_BYTES, "clip local_transforms")?;
            let mut local_transforms = Vec::with_capacity(transform_count);
            for _ in 0..transform_count {
                let translation = self.read_f32_array::<3>()?;
                let rotation = self.read_mat3()?;
                local_transforms.push(Frame {
                    translation,
                    rotation,
                });
            }
            let morph_count = self.read_count(
                MAX_MORPH_TARGETS,
                MIN_MORPH_WEIGHT_BYTES,
                "clip morph_weights",
            )?;
            let mut morph_weights = BTreeMap::new();
            for _ in 0..morph_count {
                let morph_name = self.read_str("clip morph_weight name")?;
                let weight = self.read_f32()?;
                if morph_weights.insert(morph_name, weight).is_some() {
                    return Err(invalid(
                        "duplicate morph_weight key in MOLDPAK1 animation clip",
                    ));
                }
            }
            keys.push(PoseKey {
                time,
                pose: Pose {
                    local_transforms,
                    morph_weights,
                },
            });
        }
        Ok(Clip { name, keys })
    }

    fn read_skin(&mut self) -> Result<PackSkin, ModelError> {
        let bone_count = self.read_count(MAX_BONES, MIN_BONE_BYTES, "skin bones")?;
        let mut bones = Vec::with_capacity(bone_count);
        for _ in 0..bone_count {
            let index = self.read_u32()?;
            let name = self.read_str("bone name")?;
            let parent = self.read_opt_u32("bone parent")?;
            let rest_translation = self.read_f32_array::<3>()?;
            let rest_rotation = self.read_mat3()?;
            let inverse_bind_matrix = self.read_f32_array::<16>()?;
            bones.push(PackBone {
                index,
                name,
                parent,
                rest_translation,
                rest_rotation,
                inverse_bind_matrix,
            });
        }

        let joint_count = self.read_count(MAX_VERTICES, 8, "skin joints")?;
        let mut joints = Vec::with_capacity(joint_count);
        for _ in 0..joint_count {
            joints.push([
                self.read_u16()?,
                self.read_u16()?,
                self.read_u16()?,
                self.read_u16()?,
            ]);
        }

        let weights = self.read_f32_vec::<4>(MAX_VERTICES, "skin weights")?;

        let morph_count = self.read_count(
            MAX_MORPH_TARGETS,
            MIN_MORPH_TARGET_BYTES,
            "skin morph_targets",
        )?;
        let mut morph_targets = Vec::with_capacity(morph_count);
        for _ in 0..morph_count {
            let name = self.read_str("morph target name")?;
            let position_deltas = self.read_f32_vec::<3>(MAX_VERTICES, "morph position_deltas")?;
            let normal_deltas = self.read_f32_vec::<3>(MAX_VERTICES, "morph normal_deltas")?;
            morph_targets.push(PackMorphTarget {
                name,
                position_deltas,
                normal_deltas,
            });
        }

        let clip_count = self.read_count(MAX_CLIPS, MIN_CLIP_BYTES, "skin clips")?;
        let mut clips = Vec::with_capacity(clip_count);
        for _ in 0..clip_count {
            clips.push(self.read_clip()?);
        }

        Ok(PackSkin {
            bones,
            joints,
            weights,
            morph_targets,
            clips,
        })
    }

    fn read_asset(&mut self) -> Result<PackAsset, ModelError> {
        let name = self.read_str("asset name")?;

        let mat_count = self.read_count(MAX_MATERIALS, MIN_MATERIAL_BYTES, "asset materials")?;
        let mut materials = Vec::with_capacity(mat_count);
        for _ in 0..mat_count {
            materials.push(self.read_material()?);
        }

        let tex_count = self.read_count(MAX_TEXTURES, MIN_TEXTURE_BYTES, "asset textures")?;
        let mut textures = Vec::with_capacity(tex_count);
        for _ in 0..tex_count {
            let uri = self.read_str("texture uri")?;
            let byte_len = self.read_count(MAX_TEXTURE_BYTES, 1, "texture png_bytes")?;
            let png_bytes = self.read_bytes(byte_len)?.to_vec();
            textures.push(PackTexture { uri, png_bytes });
        }

        let lod_count = self.read_count(MAX_LODS, MIN_MESH_BYTES, "asset lods")?;
        let mut lods = Vec::with_capacity(lod_count);
        for _ in 0..lod_count {
            lods.push(self.read_mesh()?);
        }

        let col_count = self.read_count(MAX_COLLIDERS, MIN_COLLIDER_BYTES, "asset colliders")?;
        let mut colliders = Vec::with_capacity(col_count);
        for _ in 0..col_count {
            colliders.push(self.read_collider()?);
        }

        let skin = if self.read_bool("asset has_skin")? {
            Some(self.read_skin()?)
        } else {
            None
        };

        Ok(PackAsset {
            name,
            materials,
            textures,
            lods,
            colliders,
            skin,
        })
    }

    fn read_scene(&mut self) -> Result<PackScene, ModelError> {
        let name = self.read_str("scene name")?;
        let bounds = self.read_bounds()?;
        let inst_count = self.read_count(
            MAX_SCENE_INSTANCES,
            MIN_SCENE_INSTANCE_BYTES,
            "scene instances",
        )?;
        let mut instances = Vec::with_capacity(inst_count);
        for _ in 0..inst_count {
            let inst_name = self.read_str("instance name")?;
            let prototype = self.read_str("instance prototype")?;
            let layer = self.read_str("instance layer")?;
            let translation = self.read_f32_array::<3>()?;
            let rotation_quat = self.read_f32_array::<4>()?;
            let scale = self.read_f32_array::<3>()?;
            let matrix = self.read_f32_array::<16>()?;
            instances.push(PackSceneInstance {
                name: inst_name,
                prototype,
                layer,
                translation,
                rotation_quat,
                scale,
                matrix,
            });
        }
        Ok(PackScene {
            name,
            bounds,
            instances,
        })
    }
}

impl MoldPack {
    /// Encode this pack into a deterministic little-endian `MOLDPAK1` binary buffer.
    pub fn to_bytes(&self) -> Result<Vec<u8>, ModelError> {
        let asset_count = check_len(self.assets.len(), MAX_ASSETS, "assets")?;
        let scene_count = check_len(self.scenes.len(), MAX_SCENES, "scenes")?;

        let mut buf = Vec::with_capacity(MOLDPAK_HEADER_BYTES + 256);
        // 32-byte header: magic (8), version (4), flags (4), asset_count (4),
        // scene_count (4), content_hash placeholder (8).
        buf.extend_from_slice(MOLDPAK_MAGIC);
        write_u32(&mut buf, MOLDPAK_VERSION);
        write_u32(&mut buf, 0);
        write_u32(&mut buf, asset_count);
        write_u32(&mut buf, scene_count);
        buf.extend_from_slice(&0u64.to_le_bytes());
        debug_assert_eq!(buf.len(), MOLDPAK_HEADER_BYTES);

        for asset in &self.assets {
            write_asset(&mut buf, asset)?;
        }
        for scene in &self.scenes {
            write_scene(&mut buf, scene)?;
        }

        let content_hash = fnv1a64(&buf[MOLDPAK_HEADER_BYTES..]);
        buf[24..32].copy_from_slice(&content_hash.to_le_bytes());
        Ok(buf)
    }

    /// Inspect and validate the 32-byte `MOLDPAK1` header without decoding the payload.
    pub fn inspect_header(bytes: &[u8]) -> Result<MoldPackHeader, ModelError> {
        if bytes.len() < MOLDPAK_HEADER_BYTES {
            return Err(invalid(format!(
                "MOLDPAK1 buffer too short for header ({} < {MOLDPAK_HEADER_BYTES} bytes)",
                bytes.len()
            )));
        }
        if &bytes[0..8] != MOLDPAK_MAGIC {
            return Err(invalid("invalid MOLDPAK1 magic bytes"));
        }
        let version = u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]);
        if version != MOLDPAK_VERSION {
            return Err(invalid(format!(
                "unsupported MOLDPAK1 version {version} (expected {MOLDPAK_VERSION})"
            )));
        }
        let flags = u32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]);
        let asset_count = u32::from_le_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
        let scene_count = u32::from_le_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
        let content_hash = u64::from_le_bytes([
            bytes[24], bytes[25], bytes[26], bytes[27], bytes[28], bytes[29], bytes[30], bytes[31],
        ]);
        Ok(MoldPackHeader {
            version,
            flags,
            asset_count,
            scene_count,
            content_hash,
        })
    }

    /// Verify checksum and decode a `MOLDPAK1` binary buffer without allocating unbounded buffers.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, ModelError> {
        let header = Self::inspect_header(bytes)?;
        if header.flags != 0 {
            return Err(invalid(format!(
                "unsupported MOLDPAK1 header flags: {:#x}",
                header.flags
            )));
        }
        let actual_hash = fnv1a64(&bytes[MOLDPAK_HEADER_BYTES..]);
        if actual_hash != header.content_hash {
            return Err(invalid(format!(
                "MOLDPAK1 payload checksum mismatch: header={:#018x}, computed={:#018x}",
                header.content_hash, actual_hash
            )));
        }

        let mut reader = Reader::new(bytes, MOLDPAK_HEADER_BYTES);
        let asset_count = reader.check_count(
            header.asset_count as usize,
            MAX_ASSETS,
            MIN_ASSET_BYTES,
            "assets",
        )?;
        let mut assets = Vec::with_capacity(asset_count);
        for _ in 0..asset_count {
            assets.push(reader.read_asset()?);
        }

        let scene_count = reader.check_count(
            header.scene_count as usize,
            MAX_SCENES,
            MIN_SCENE_BYTES,
            "scenes",
        )?;
        let mut scenes = Vec::with_capacity(scene_count);
        for _ in 0..scene_count {
            scenes.push(reader.read_scene()?);
        }

        if reader.pos != bytes.len() {
            return Err(invalid(format!(
                "trailing {} bytes after MOLDPAK1 payload",
                bytes.len() - reader.pos
            )));
        }

        Ok(Self { assets, scenes })
    }
}

fn validate_asset_name(name: &str) -> Result<(), ModelError> {
    if name.is_empty() || name.chars().count() > 128 || name.chars().any(char::is_control) {
        return Err(invalid(
            "asset name must be non-empty, <= 128 characters, and contain no control characters",
        ));
    }
    Ok(())
}

type PackVertexKey = ([u32; 3], [u32; 3], [u32; 2], [u32; 4], [u32; 4]);
type MorphSource = (Vec<[f32; 3]>, Vec<[[f32; 3]; 3]>);

#[allow(clippy::too_many_arguments)]
fn build_pack_mesh_and_skin(
    name: String,
    lod_level: u32,
    mesh: &PolyMesh,
    slot_to_index: &BTreeMap<u32, u32>,
    max_distance_error: f32,
    max_normal_error_deg: f32,
    skin: Option<&Definition>,
) -> Result<(PackMesh, Option<PackSkin>), ModelError> {
    if mesh.faces.is_empty() || mesh.vertices.is_empty() {
        return Err(invalid("cannot build PackMesh from an empty mesh"));
    }
    crate::validate(mesh)?;
    let (normals, face_tris) = crate::shading::corner_normals_with_face_triangles(mesh)?;
    let tri_tangents = crate::game::export::tangents(mesh)?;
    let triangle_count = face_tris.len();

    let mut groups: BTreeMap<u32, Vec<(usize, FaceId, [usize; 3])>> = BTreeMap::new();
    for (tri_idx, (face_id, corners)) in face_tris.into_iter().enumerate() {
        let slot = mesh.faces[&face_id].material;
        groups
            .entry(slot)
            .or_default()
            .push((tri_idx, face_id, corners));
    }

    struct SkinBuilder {
        bones: Vec<PackBone>,
        vertex_ordinals: BTreeMap<VertexId, usize>,
        packed_skin: Vec<([u16; 4], [f32; 4])>,
        joints: Vec<[u16; 4]>,
        weights: Vec<[f32; 4]>,
        morph_sources: Vec<MorphSource>,
        morph_targets: Vec<PackMorphTarget>,
        clips: Vec<Clip>,
    }

    let mut skin_builder = if let Some(def) = skin {
        if def.weights.len() != mesh.vertices.len() {
            return Err(invalid(format!(
                "skin weight count ({}) does not match mesh vertex count ({})",
                def.weights.len(),
                mesh.vertices.len()
            )));
        }
        let inv_binds = character_skin::inverse_bind_matrices(def);
        if inv_binds.len() != def.bones.len() {
            return Err(invalid(format!(
                "inverse bind matrix count ({}) does not match bone count ({})",
                inv_binds.len(),
                def.bones.len()
            )));
        }

        let mut bones = Vec::with_capacity(def.bones.len());
        for (idx, (bone, inverse_bind_matrix)) in def.bones.iter().zip(inv_binds).enumerate() {
            let index =
                u32::try_from(idx).map_err(|_| invalid("skeleton bone index exceeds u32"))?;
            bones.push(PackBone {
                index,
                name: bone.name.clone(),
                parent: bone.parent,
                rest_translation: bone.rest_local.translation,
                rest_rotation: bone.rest_local.rotation,
                inverse_bind_matrix,
            });
        }

        let vertex_ordinals: BTreeMap<VertexId, usize> = mesh
            .vertices
            .keys()
            .enumerate()
            .map(|(ordinal, &vid)| (vid, ordinal))
            .collect();

        let mut packed_skin = Vec::with_capacity(def.weights.len());
        for (v_idx, influences) in def.weights.iter().enumerate() {
            if influences.is_empty() || influences.len() > 4 {
                return Err(invalid(format!(
                    "vertex {v_idx} must have 1..=4 skin influences (got {})",
                    influences.len()
                )));
            }
            let mut j = [0u16; 4];
            let mut w = [0.0_f32; 4];
            for (slot, inf) in influences.iter().enumerate() {
                j[slot] = u16::try_from(inf.bone).map_err(|_| {
                    invalid(format!(
                        "vertex {v_idx} bone index {} exceeds u16 GPU joint limit",
                        inf.bone
                    ))
                })?;
                w[slot] = inf.weight;
            }
            packed_skin.push((j, w));
        }

        let mut morph_sources: Vec<MorphSource> = Vec::with_capacity(def.morph_targets.len());
        let mut morph_targets: Vec<PackMorphTarget> = Vec::with_capacity(def.morph_targets.len());
        if !def.morph_targets.is_empty() {
            let v_count = mesh.vertices.len();
            let ctx = character_skin::DeformContext::new(mesh, def.binding.source_revision, def)?;
            for target in &def.morph_targets {
                let mut dense_pos = vec![[0.0_f32; 3]; v_count];
                for delta in &target.deltas {
                    let idx = delta.vertex as usize;
                    if idx >= v_count {
                        return Err(invalid(format!(
                            "morph target '{}' vertex index {idx} out of bounds ({v_count})",
                            target.name
                        )));
                    }
                    dense_pos[idx] = delta.offset;
                }
                let unit_pose = Pose {
                    morph_weights: BTreeMap::from([(target.name.clone(), 1.0)]),
                    ..Pose::default()
                };
                let deformed = ctx.deform_pose(mesh, def, &unit_pose)?;
                if deformed.corner_normals.len() != normals.len() {
                    return Err(invalid(format!(
                        "morph target '{}' corner normal count ({}) does not match rest mesh ({})",
                        target.name,
                        deformed.corner_normals.len(),
                        normals.len()
                    )));
                }
                morph_sources.push((dense_pos, deformed.corner_normals));
                morph_targets.push(PackMorphTarget {
                    name: target.name.clone(),
                    position_deltas: Vec::with_capacity(triangle_count * 2),
                    normal_deltas: Vec::with_capacity(triangle_count * 2),
                });
            }
        }

        Some(SkinBuilder {
            bones,
            vertex_ordinals,
            packed_skin,
            joints: Vec::with_capacity(triangle_count * 2),
            weights: Vec::with_capacity(triangle_count * 2),
            morph_sources,
            morph_targets,
            clips: def.clips.clone(),
        })
    } else {
        None
    };

    let has_colors = !mesh.game_attributes.colors.is_empty();
    let mut positions = Vec::with_capacity(triangle_count * 2);
    let mut out_normals = Vec::with_capacity(triangle_count * 2);
    let mut uvs = Vec::with_capacity(triangle_count * 2);
    let mut tangents = Vec::with_capacity(triangle_count * 2);
    let mut colors = if has_colors {
        Vec::with_capacity(triangle_count * 2)
    } else {
        Vec::new()
    };
    let mut indices = Vec::with_capacity(triangle_count * 3);
    let mut submeshes = Vec::with_capacity(groups.len());

    let mut min_b = [f32::INFINITY; 3];
    let mut max_b = [f32::NEG_INFINITY; 3];

    for (material_slot, tris) in groups {
        let material_index = *slot_to_index.get(&material_slot).ok_or_else(|| {
            invalid(format!(
                "missing deduplicated material slot {material_slot}"
            ))
        })?;
        let index_offset =
            u32::try_from(indices.len()).map_err(|_| invalid("mesh index count exceeds u32"))?;
        let mut vertex_map: BTreeMap<PackVertexKey, u32> = BTreeMap::new();

        for (tri_idx, face_id, corners) in tris {
            let face = &mesh.faces[&face_id];
            let face_colors = if has_colors {
                mesh.game_attributes.colors.get(&face_id)
            } else {
                None
            };
            for (k, corner) in corners.into_iter().enumerate() {
                let vid = face.vertices[corner];
                let pos = mesh.vertices[&vid];
                let norm = normals[tri_idx][k];
                let uv = face.corner_uvs[corner];
                let tan = tri_tangents[tri_idx][k];
                let color = if has_colors {
                    face_colors.map_or([1.0_f32; 4], |v| v[corner])
                } else {
                    [0.0_f32; 4]
                };

                min_b = std::array::from_fn(|j| min_b[j].min(pos[j]));
                max_b = std::array::from_fn(|j| max_b[j].max(pos[j]));

                let key: PackVertexKey = (
                    pos.map(f32::to_bits),
                    norm.map(f32::to_bits),
                    uv.map(f32::to_bits),
                    tan.map(f32::to_bits),
                    if has_colors {
                        color.map(f32::to_bits)
                    } else {
                        [0u32; 4]
                    },
                );

                let vert_idx = if let Some(&existing) = vertex_map.get(&key) {
                    existing
                } else {
                    let next = u32::try_from(positions.len())
                        .map_err(|_| invalid("mesh vertex count exceeds u32"))?;
                    positions.push(pos);
                    out_normals.push(norm);
                    uvs.push(uv);
                    tangents.push(tan);
                    if has_colors {
                        colors.push(color);
                    }
                    if let Some(sb) = &mut skin_builder {
                        let v_ord = sb.vertex_ordinals[&vid];
                        let (j, w) = sb.packed_skin[v_ord];
                        sb.joints.push(j);
                        sb.weights.push(w);
                        for ((dense_pos, morph_normals), dst) in
                            sb.morph_sources.iter().zip(sb.morph_targets.iter_mut())
                        {
                            dst.position_deltas.push(dense_pos[v_ord]);
                            let mn = morph_normals[tri_idx][k];
                            dst.normal_deltas.push([
                                mn[0] - norm[0],
                                mn[1] - norm[1],
                                mn[2] - norm[2],
                            ]);
                        }
                    }
                    vertex_map.insert(key, next);
                    next
                };
                indices.push(vert_idx);
            }
        }

        let end_index =
            u32::try_from(indices.len()).map_err(|_| invalid("mesh index count exceeds u32"))?;
        submeshes.push(PackSubMesh {
            material_index,
            material_slot,
            index_offset,
            index_count: end_index - index_offset,
        });
    }

    let pack_skin = skin_builder.map(|sb| PackSkin {
        bones: sb.bones,
        joints: sb.joints,
        weights: sb.weights,
        morph_targets: sb.morph_targets,
        clips: sb.clips,
    });

    Ok((
        PackMesh {
            name,
            lod_level,
            positions,
            normals: out_normals,
            uvs,
            tangents,
            colors,
            indices,
            submeshes,
            bounds: (min_b, max_b),
            max_distance_error,
            max_normal_error_deg,
        },
        pack_skin,
    ))
}

fn build_pack_collider(
    name: String,
    kind: String,
    mesh: &PolyMesh,
) -> Result<PackCollider, ModelError> {
    if mesh.faces.is_empty() || mesh.vertices.is_empty() {
        return Err(invalid("cannot build PackCollider from an empty mesh"));
    }
    crate::validate(mesh)?;
    let (normals, face_tris) = crate::shading::corner_normals_with_face_triangles(mesh)?;
    let tri_count = face_tris.len();

    let mut positions = Vec::with_capacity(tri_count * 2);
    let mut out_normals = Vec::with_capacity(tri_count * 2);
    let mut indices = Vec::with_capacity(tri_count * 3);
    let mut min_b = [f32::INFINITY; 3];
    let mut max_b = [f32::NEG_INFINITY; 3];

    type ColKey = ([u32; 3], [u32; 3]);
    let mut vertex_map: BTreeMap<ColKey, u32> = BTreeMap::new();

    for (tri_idx, (face_id, corners)) in face_tris.into_iter().enumerate() {
        let face = &mesh.faces[&face_id];
        for (k, corner) in corners.into_iter().enumerate() {
            let pos = mesh.vertices[&face.vertices[corner]];
            let norm = normals[tri_idx][k];
            min_b = std::array::from_fn(|j| min_b[j].min(pos[j]));
            max_b = std::array::from_fn(|j| max_b[j].max(pos[j]));
            let key: ColKey = (pos.map(f32::to_bits), norm.map(f32::to_bits));
            let vert_idx = if let Some(&existing) = vertex_map.get(&key) {
                existing
            } else {
                let next = u32::try_from(positions.len())
                    .map_err(|_| invalid("collider vertex count exceeds u32"))?;
                positions.push(pos);
                out_normals.push(norm);
                vertex_map.insert(key, next);
                next
            };
            indices.push(vert_idx);
        }
    }

    Ok(PackCollider {
        name,
        kind,
        positions,
        normals: out_normals,
        indices,
        bounds: (min_b, max_b),
    })
}

/// Build a complete GPU-ready [`PackAsset`] from validated source polygon meshes,
/// materials, embedded PNG textures, collision proxies, and optional skinning definition.
#[allow(clippy::too_many_arguments)]
pub fn pack_asset_from_mesh(
    name: &str,
    lod0: &PolyMesh,
    lods: &[(usize, PolyMesh, f32, f32)],
    colliders: &[(String, String, PolyMesh)],
    materials: &BTreeMap<u32, crate::game::export::Material>,
    embedded_textures: &crate::game::export::EmbeddedTextures,
    skin: Option<&crate::character_skin::Definition>,
) -> Result<PackAsset, ModelError> {
    validate_asset_name(name)?;
    if lod0.faces.is_empty() || lod0.vertices.is_empty() {
        return Err(invalid("cannot pack an asset from an empty LOD0 mesh"));
    }

    let mut used_slots = BTreeSet::<u32>::new();
    for face in lod0.faces.values() {
        used_slots.insert(face.material);
    }
    for (_, lod_mesh, _, _) in lods {
        for face in lod_mesh.faces.values() {
            used_slots.insert(face.material);
        }
    }

    let mut out_materials = Vec::with_capacity(used_slots.len());
    let mut slot_to_index = BTreeMap::<u32, u32>::new();
    for slot in used_slots {
        let mat = materials.get(&slot).cloned().unwrap_or_else(|| Material {
            name: Some(format!("material_{slot}")),
            ..Default::default()
        });
        let index = u32::try_from(out_materials.len())
            .map_err(|_| invalid("material count exceeds u32"))?;
        out_materials.push(mat);
        slot_to_index.insert(slot, index);
    }

    let textures: Vec<PackTexture> = embedded_textures
        .iter()
        .map(|(uri, png_bytes)| PackTexture {
            uri: uri.clone(),
            png_bytes: png_bytes.clone(),
        })
        .collect();

    let (lod0_pack, pack_skin) = build_pack_mesh_and_skin(
        format!("{name}_LOD0"),
        0,
        lod0,
        &slot_to_index,
        0.0,
        0.0,
        skin,
    )?;

    let mut pack_lods = Vec::with_capacity(1 + lods.len());
    pack_lods.push(lod0_pack);
    for (level, lod_mesh, max_dist_err, max_norm_err) in lods {
        let lod_level = u32::try_from(*level).map_err(|_| invalid("LOD level exceeds u32"))?;
        let (pack_lod, _) = build_pack_mesh_and_skin(
            format!("{name}_LOD{level}"),
            lod_level,
            lod_mesh,
            &slot_to_index,
            *max_dist_err,
            *max_norm_err,
            None,
        )?;
        pack_lods.push(pack_lod);
    }

    let mut pack_colliders = Vec::with_capacity(colliders.len());
    for (col_name, kind, col_mesh) in colliders {
        pack_colliders.push(build_pack_collider(
            col_name.clone(),
            kind.clone(),
            col_mesh,
        )?);
    }

    Ok(PackAsset {
        name: name.to_owned(),
        materials: out_materials,
        textures,
        lods: pack_lods,
        colliders: pack_colliders,
        skin: pack_skin,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::character_skin::{
        AnimationPreset, AutoSkinOptions, MorphPreset, RigPreset, add_or_replace_morph_target,
        auto_bind, preset_bones, procedural_clip, procedural_morph_target,
    };
    use crate::game::export::EmbeddedTextures;
    use crate::{Operation, Primitive, plan_and_evaluate};

    fn make_box(size: [f32; 3], subdivide_segments: u32) -> PolyMesh {
        let (_, base) = plan_and_evaluate(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box { size }),
        )
        .unwrap();
        if subdivide_segments <= 1 {
            return base;
        }
        let faces = base.faces.keys().copied().collect();
        let (_, subdivided) = plan_and_evaluate(
            &base,
            &Operation::SubdivideFaces {
                faces,
                segments: subdivide_segments,
            },
        )
        .unwrap();
        subdivided
    }

    fn make_test_png(rgba: [u8; 4]) -> Vec<u8> {
        let mut bytes = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut bytes, 2, 2);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().unwrap();
            let pixels: Vec<u8> = std::iter::repeat_n(rgba, 4).flatten().collect();
            writer.write_image_data(&pixels).unwrap();
        }
        bytes
    }

    #[test]
    fn moldpack_roundtrip_static_pbr_vcolor_lods_colliders_skin_morphs_and_scene() {
        // 1. Static asset with 4-PNG PBR material, COLOR_0 vertex colors, LOD1, and collider.
        let mut prop_lod0 = make_box([1.2, 0.8, 1.0], 2);
        for (&face_id, face) in &prop_lod0.faces {
            let corner_colors: Vec<[f32; 4]> = (0..face.vertices.len())
                .map(|i| {
                    let t = i as f32 / face.vertices.len().max(1) as f32;
                    [0.2 + 0.6 * t, 0.4, 0.9 - 0.5 * t, 1.0]
                })
                .collect();
            prop_lod0
                .game_attributes
                .colors
                .insert(face_id, corner_colors);
        }
        let prop_lod1 = make_box([1.2, 0.8, 1.0], 1);
        let prop_col = make_box([1.25, 0.85, 1.05], 1);

        let mut prop_materials = BTreeMap::new();
        prop_materials.insert(
            0,
            Material {
                name: Some("weathered_crate".into()),
                base_color: [0.85, 0.8, 0.75, 1.0],
                metallic: 0.15,
                roughness: 0.65,
                double_sided: true,
                alpha_mode: Some(AlphaMode::Mask),
                alpha_cutoff: 0.4,
                base_color_texture: Some(TextureReference {
                    uri: "crate_albedo.png".into(),
                    tex_coord: 0,
                }),
                metallic_roughness_texture: Some(TextureReference {
                    uri: "crate_mr.png".into(),
                    tex_coord: 0,
                }),
                normal_texture: Some(TextureReference {
                    uri: "crate_normal.png".into(),
                    tex_coord: 0,
                }),
                emissive_factor: [0.05, 0.02, 0.0],
                normal_scale: Some(0.85),
                occlusion_texture: Some(TextureReference {
                    uri: "crate_ao.png".into(),
                    tex_coord: 0,
                }),
                occlusion_strength: Some(0.9),
            },
        );

        let mut prop_textures = EmbeddedTextures::new();
        prop_textures.insert(
            "crate_albedo.png".into(),
            make_test_png([210, 180, 140, 255]),
        );
        prop_textures.insert("crate_mr.png".into(), make_test_png([0, 165, 38, 255]));
        prop_textures.insert(
            "crate_normal.png".into(),
            make_test_png([128, 128, 255, 255]),
        );
        prop_textures.insert("crate_ao.png".into(), make_test_png([220, 220, 220, 255]));

        let prop_asset = pack_asset_from_mesh(
            "crate_hero",
            &prop_lod0,
            &[(1, prop_lod1, 0.015, 3.5)],
            &[("crate_hull".into(), "convex_hull".into(), prop_col)],
            &prop_materials,
            &prop_textures,
            None,
        )
        .unwrap();

        assert_eq!(prop_asset.textures.len(), 4);
        assert_eq!(prop_asset.lods.len(), 2);
        assert_eq!(
            prop_asset.lods[0].colors.len(),
            prop_asset.lods[0].positions.len()
        );
        assert!(prop_asset.lods[1].colors.is_empty());
        assert_eq!(prop_asset.colliders.len(), 1);
        assert!(prop_asset.skin.is_none());

        // 2. Skinned + morphed + animated asset.
        let char_mesh = make_box([0.8, 0.8, 2.4], 3);
        let bones = preset_bones(&char_mesh, RigPreset::SpineChain, Some(4)).unwrap();
        let mut def = auto_bind(&char_mesh, 1, bones, &AutoSkinOptions::default())
            .unwrap()
            .definition;
        let inflate =
            procedural_morph_target(&char_mesh, MorphPreset::Inflate, "inflate", 0.6).unwrap();
        add_or_replace_morph_target(&char_mesh, 1, &mut def, inflate).unwrap();

        let mut clip =
            procedural_clip(&def, AnimationPreset::WindSway, 1.5, 0.8, Some("sway")).unwrap();
        if let Some(mid) = clip.keys.get_mut(1) {
            mid.pose.morph_weights.insert("inflate".into(), 0.75);
        }
        def.clips.push(clip);

        let char_asset = pack_asset_from_mesh(
            "banner_pole",
            &char_mesh,
            &[],
            &[],
            &BTreeMap::new(),
            &EmbeddedTextures::new(),
            Some(&def),
        )
        .unwrap();

        let skin = char_asset.skin.as_ref().unwrap();
        let v_count = char_asset.lods[0].positions.len();
        assert_eq!(skin.bones.len(), 4);
        assert_eq!(skin.joints.len(), v_count);
        assert_eq!(skin.weights.len(), v_count);
        assert_eq!(skin.morph_targets.len(), 1);
        assert_eq!(skin.morph_targets[0].position_deltas.len(), v_count);
        assert_eq!(skin.morph_targets[0].normal_deltas.len(), v_count);
        assert_eq!(skin.clips.len(), 1);

        // 3. Instanced PackScene.
        let scene = PackScene {
            name: "courtyard".into(),
            bounds: ([-5.0, -5.0, 0.0], [5.0, 5.0, 3.0]),
            instances: vec![
                PackSceneInstance {
                    name: "crate_01".into(),
                    prototype: "crate_hero".into(),
                    layer: "props".into(),
                    translation: [1.5, -2.0, 0.5],
                    rotation_quat: [0.0, 0.0, 0.0, 1.0],
                    scale: [1.0, 1.0, 1.0],
                    matrix: [
                        1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 1.5, -2.0, 0.5,
                        1.0,
                    ],
                },
                PackSceneInstance {
                    name: "banner_01".into(),
                    prototype: "banner_pole".into(),
                    layer: "animated".into(),
                    translation: [-1.0, 0.5, 0.0],
                    rotation_quat: [0.0, 0.0, 0.707_106_77, 0.707_106_77],
                    scale: [1.0, 1.0, 1.2],
                    matrix: [
                        0.0, 1.0, 0.0, 0.0, -1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.2, 0.0, -1.0, 0.5,
                        0.0, 1.0,
                    ],
                },
            ],
        };

        let original = MoldPack {
            assets: vec![prop_asset, char_asset],
            scenes: vec![scene],
        };

        let bytes = original.to_bytes().unwrap();
        let header = MoldPack::inspect_header(&bytes).unwrap();
        assert_eq!(header.version, MOLDPAK_VERSION);
        assert_eq!(header.flags, 0);
        assert_eq!(header.asset_count, 2);
        assert_eq!(header.scene_count, 1);
        assert_eq!(header.content_hash, fnv1a64(&bytes[MOLDPAK_HEADER_BYTES..]));

        let decoded = MoldPack::from_bytes(&bytes).unwrap();
        assert_eq!(decoded, original);
    }

    #[test]
    fn moldpack_rejects_corrupt_hash_bad_magic_and_truncated_input() {
        let mesh = make_box([1.0, 1.0, 1.0], 1);
        let asset = pack_asset_from_mesh(
            "unit_cube",
            &mesh,
            &[],
            &[],
            &BTreeMap::new(),
            &EmbeddedTextures::new(),
            None,
        )
        .unwrap();
        let pack = MoldPack {
            assets: vec![asset],
            scenes: vec![],
        };
        let bytes = pack.to_bytes().unwrap();
        assert!(bytes.len() > MOLDPAK_HEADER_BYTES + 16);

        // 1. Flip 1 bit in payload -> checksum verification must fail.
        let mut corrupt = bytes.clone();
        let flip_idx = MOLDPAK_HEADER_BYTES + 4;
        corrupt[flip_idx] ^= 0x01;
        assert!(MoldPack::from_bytes(&corrupt).is_err());

        // 2. Truncated input (both mid-payload and sub-header) -> must fail.
        assert!(MoldPack::from_bytes(&bytes[..bytes.len() - 1]).is_err());
        assert!(MoldPack::from_bytes(&bytes[..MOLDPAK_HEADER_BYTES + 8]).is_err());
        assert!(MoldPack::from_bytes(&bytes[..MOLDPAK_HEADER_BYTES - 1]).is_err());
        assert!(MoldPack::inspect_header(&bytes[..16]).is_err());

        // 3. Wrong magic -> both inspect_header and from_bytes must fail.
        let mut bad_magic = bytes.clone();
        bad_magic[0..8].copy_from_slice(b"NOPEPAK1");
        assert!(MoldPack::inspect_header(&bad_magic).is_err());
        assert!(MoldPack::from_bytes(&bad_magic).is_err());

        // 4. Trailing bytes after valid payload (even with recomputed hash) -> must fail.
        let mut trailing = bytes.clone();
        trailing.push(0xAA);
        let recomputed = fnv1a64(&trailing[MOLDPAK_HEADER_BYTES..]);
        trailing[24..32].copy_from_slice(&recomputed.to_le_bytes());
        assert!(MoldPack::from_bytes(&trailing).is_err());
    }
}
