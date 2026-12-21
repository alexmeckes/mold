//! Zero-parse little-endian `MOLDPAK1` binary asset & scene container format.
//!
//! Stores GPU-ready deduplicated mesh buffers (LODs, vertex colors, submeshes),
//! convex collision proxies, PBR materials, embedded PNG textures, skinning
//! skeletons/weights/morph targets/clips, and instanced scenes with a 32-byte
//! header protected by a deterministic FNV-1a64 payload checksum.

use crate::assembly::Frame;
use crate::character_skin::{self, Clip, Definition, Pose, PoseKey};
use crate::game::export::{AlphaMode, Material, TextureReference};
use crate::{FaceId, ModelError, PolyMesh, invalid};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const MOLDPAK_MAGIC: &[u8; 8] = b"MOLDPAK1";
pub const MOLDPAK_VERSION: u32 = 1;
pub const MOLDPAK_HEADER_BYTES: usize = 32;
pub const MOLDPAK_FLAG_INDEXED: u32 = 1;
pub const MOLDPAK_FLAG_EXTENDED_SKIN: u32 = 1 << 1;

const MOLDPAK_KNOWN_FLAGS: u32 = MOLDPAK_FLAG_INDEXED | MOLDPAK_FLAG_EXTENDED_SKIN;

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
const MAX_RAGDOLL_CAPSULES: usize = MAX_BONES;
const MAX_SOCKETS: usize = 1_024;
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
const MIN_RAGDOLL_CAPSULE_BYTES: usize = 62;
const MIN_SOCKET_BYTES: usize = 40;
const MIN_SCENE_INSTANCE_BYTES: usize = 116;
const MIN_DIR_ENTRY_BYTES: usize = 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MoldPackHeader {
    pub version: u32,
    pub flags: u32,
    pub asset_count: u32,
    pub scene_count: u32,
    pub content_hash: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackEntryRef {
    pub name: String,
    pub index: u32,
    pub byte_offset: u64,
    pub byte_len: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MoldPackIndex {
    pub header: MoldPackHeader,
    pub assets: Vec<PackEntryRef>,
    pub scenes: Vec<PackEntryRef>,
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
pub struct PackRagdollCapsule {
    pub bone_index: u32,
    pub bone_name: String,
    pub parent_bone: Option<u32>,
    pub start: [f32; 3],
    pub end: [f32; 3],
    pub radius: f32,
    pub mass_kg: f32,
    pub swing_x_rad: f32,
    pub swing_y_rad: f32,
    pub twist_min_rad: f32,
    pub twist_max_rad: f32,
    pub damping: f32,
    pub has_joint_limit: bool,
}

impl PackRagdollCapsule {
    pub fn from_bone_capsule(c: &crate::character_skin::BoneCapsule) -> Self {
        let (swing_x_rad, swing_y_rad, twist_min_rad, twist_max_rad, damping, has_joint_limit) =
            match &c.joint_limit {
                Some(lim) => (
                    lim.swing_x_rad,
                    lim.swing_y_rad,
                    lim.twist_min_rad,
                    lim.twist_max_rad,
                    lim.damping,
                    true,
                ),
                None => (0.0, 0.0, 0.0, 0.0, 0.0, false),
            };
        Self {
            bone_index: c.bone_index as u32,
            bone_name: c.bone_name.clone(),
            parent_bone: c.parent_bone.map(|p| p as u32),
            start: c.start,
            end: c.end,
            radius: c.radius,
            mass_kg: c.mass_kg,
            swing_x_rad,
            swing_y_rad,
            twist_min_rad,
            twist_max_rad,
            damping,
            has_joint_limit,
        }
    }

    pub fn to_bone_capsule(&self) -> crate::character_skin::BoneCapsule {
        crate::character_skin::BoneCapsule {
            bone_index: self.bone_index as usize,
            bone_name: self.bone_name.clone(),
            parent_bone: self.parent_bone.map(|p| p as usize),
            start: self.start,
            end: self.end,
            radius: self.radius,
            mass_kg: self.mass_kg,
            joint_limit: self
                .has_joint_limit
                .then_some(crate::character_skin::JointLimit {
                    swing_x_rad: self.swing_x_rad,
                    swing_y_rad: self.swing_y_rad,
                    twist_min_rad: self.twist_min_rad,
                    twist_max_rad: self.twist_max_rad,
                    damping: self.damping,
                }),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PackSocket {
    pub name: String,
    pub bone_index: u32,
    pub bone_name: String,
    pub local_translation: [f32; 3],
    pub local_rotation_quat: [f32; 4],
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PackSkin {
    pub bones: Vec<PackBone>,
    pub joints: Vec<[u16; 4]>,
    pub weights: Vec<[f32; 4]>,
    pub morph_targets: Vec<PackMorphTarget>,
    pub clips: Vec<crate::character_skin::Clip>,
    #[serde(default)]
    pub ragdoll_capsules: Vec<PackRagdollCapsule>,
    #[serde(default)]
    pub sockets: Vec<PackSocket>,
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
fn write_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

#[inline]
fn write_u64(out: &mut Vec<u8>, value: u64) {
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
fn write_f32_arrays<const N: usize>(out: &mut Vec<u8>, items: &[[f32; N]]) {
    let start = out.len();
    out.resize(start + items.len() * N * 4, 0);
    let dst = &mut out[start..];
    let mut off = 0;
    for arr in items {
        for &v in arr {
            dst[off..off + 4].copy_from_slice(&v.to_bits().to_le_bytes());
            off += 4;
        }
    }
}

#[inline]
fn write_u32_slice(out: &mut Vec<u8>, items: &[u32]) {
    let start = out.len();
    out.resize(start + items.len() * 4, 0);
    let dst = &mut out[start..];
    let mut off = 0;
    for &v in items {
        dst[off..off + 4].copy_from_slice(&v.to_le_bytes());
        off += 4;
    }
}

#[inline]
fn write_u16_arrays<const N: usize>(out: &mut Vec<u8>, items: &[[u16; N]]) {
    let start = out.len();
    out.resize(start + items.len() * N * 2, 0);
    let dst = &mut out[start..];
    let mut off = 0;
    for arr in items {
        for &v in arr {
            dst[off..off + 2].copy_from_slice(&v.to_le_bytes());
            off += 2;
        }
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
    write_f32_arrays(out, &mesh.positions);

    write_len(out, mesh.normals.len(), MAX_VERTICES, "mesh normals")?;
    write_f32_arrays(out, &mesh.normals);

    write_len(out, mesh.uvs.len(), MAX_VERTICES, "mesh uvs")?;
    write_f32_arrays(out, &mesh.uvs);

    write_len(out, mesh.tangents.len(), MAX_VERTICES, "mesh tangents")?;
    write_f32_arrays(out, &mesh.tangents);

    write_len(out, mesh.colors.len(), MAX_VERTICES, "mesh colors")?;
    write_f32_arrays(out, &mesh.colors);

    write_len(out, mesh.indices.len(), MAX_INDICES, "mesh indices")?;
    write_u32_slice(out, &mesh.indices);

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
    write_f32_arrays(out, &collider.positions);

    write_len(
        out,
        collider.normals.len(),
        MAX_VERTICES,
        "collider normals",
    )?;
    write_f32_arrays(out, &collider.normals);

    write_len(out, collider.indices.len(), MAX_INDICES, "collider indices")?;
    write_u32_slice(out, &collider.indices);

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

fn write_skin(out: &mut Vec<u8>, skin: &PackSkin, extended_skin: bool) -> Result<(), ModelError> {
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
    write_u16_arrays(out, &skin.joints);

    write_len(out, skin.weights.len(), MAX_VERTICES, "skin weights")?;
    write_f32_arrays(out, &skin.weights);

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
        write_f32_arrays(out, &target.position_deltas);
        write_len(
            out,
            target.normal_deltas.len(),
            MAX_VERTICES,
            "morph normal_deltas",
        )?;
        write_f32_arrays(out, &target.normal_deltas);
    }

    write_len(out, skin.clips.len(), MAX_CLIPS, "skin clips")?;
    for clip in &skin.clips {
        write_clip(out, clip)?;
    }

    if extended_skin {
        write_len(
            out,
            skin.ragdoll_capsules.len(),
            MAX_RAGDOLL_CAPSULES,
            "skin ragdoll_capsules",
        )?;
        for cap in &skin.ragdoll_capsules {
            write_u32(out, cap.bone_index);
            write_str(out, &cap.bone_name, "ragdoll capsule bone_name")?;
            write_opt_u32(out, cap.parent_bone);
            write_f32_array(out, &cap.start);
            write_f32_array(out, &cap.end);
            write_f32(out, cap.radius);
            write_f32(out, cap.mass_kg);
            write_f32(out, cap.swing_x_rad);
            write_f32(out, cap.swing_y_rad);
            write_f32(out, cap.twist_min_rad);
            write_f32(out, cap.twist_max_rad);
            write_f32(out, cap.damping);
            write_u8(out, u8::from(cap.has_joint_limit));
        }

        write_len(out, skin.sockets.len(), MAX_SOCKETS, "skin sockets")?;
        for socket in &skin.sockets {
            write_str(out, &socket.name, "socket name")?;
            write_u32(out, socket.bone_index);
            write_str(out, &socket.bone_name, "socket bone_name")?;
            write_f32_array(out, &socket.local_translation);
            write_f32_array(out, &socket.local_rotation_quat);
        }
    }
    Ok(())
}

fn write_asset(
    out: &mut Vec<u8>,
    asset: &PackAsset,
    extended_skin: bool,
) -> Result<(), ModelError> {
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
            write_skin(out, skin, extended_skin)?;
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
    fn read_u64(&mut self) -> Result<u64, ModelError> {
        let b = self.read_bytes(8)?;
        Ok(u64::from_le_bytes([
            b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
        ]))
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

    fn read_skin(&mut self, extended_skin: bool) -> Result<PackSkin, ModelError> {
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

        let (ragdoll_capsules, sockets) = if extended_skin {
            let cap_count = self.read_count(
                MAX_RAGDOLL_CAPSULES,
                MIN_RAGDOLL_CAPSULE_BYTES,
                "skin ragdoll_capsules",
            )?;
            let mut ragdoll_capsules = Vec::with_capacity(cap_count);
            for _ in 0..cap_count {
                let bone_index = self.read_u32()?;
                let bone_name = self.read_str("ragdoll capsule bone_name")?;
                let parent_bone = self.read_opt_u32("ragdoll capsule parent_bone")?;
                let start = self.read_f32_array::<3>()?;
                let end = self.read_f32_array::<3>()?;
                let radius = self.read_f32()?;
                let mass_kg = self.read_f32()?;
                let swing_x_rad = self.read_f32()?;
                let swing_y_rad = self.read_f32()?;
                let twist_min_rad = self.read_f32()?;
                let twist_max_rad = self.read_f32()?;
                let damping = self.read_f32()?;
                let has_joint_limit = self.read_bool("ragdoll capsule has_joint_limit")?;
                ragdoll_capsules.push(PackRagdollCapsule {
                    bone_index,
                    bone_name,
                    parent_bone,
                    start,
                    end,
                    radius,
                    mass_kg,
                    swing_x_rad,
                    swing_y_rad,
                    twist_min_rad,
                    twist_max_rad,
                    damping,
                    has_joint_limit,
                });
            }

            let socket_count = self.read_count(MAX_SOCKETS, MIN_SOCKET_BYTES, "skin sockets")?;
            let mut sockets = Vec::with_capacity(socket_count);
            for _ in 0..socket_count {
                let name = self.read_str("socket name")?;
                let bone_index = self.read_u32()?;
                let bone_name = self.read_str("socket bone_name")?;
                let local_translation = self.read_f32_array::<3>()?;
                let local_rotation_quat = self.read_f32_array::<4>()?;
                sockets.push(PackSocket {
                    name,
                    bone_index,
                    bone_name,
                    local_translation,
                    local_rotation_quat,
                });
            }
            (ragdoll_capsules, sockets)
        } else {
            (Vec::new(), Vec::new())
        };

        Ok(PackSkin {
            bones,
            joints,
            weights,
            morph_targets,
            clips,
            ragdoll_capsules,
            sockets,
        })
    }

    fn read_asset(&mut self, extended_skin: bool) -> Result<PackAsset, ModelError> {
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
            Some(self.read_skin(extended_skin)?)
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

    fn read_directory(
        &mut self,
        header: MoldPackHeader,
        total_bytes: usize,
    ) -> Result<MoldPackIndex, ModelError> {
        let asset_dir_count = self.read_count(MAX_ASSETS, MIN_DIR_ENTRY_BYTES, "index assets")?;
        if asset_dir_count != header.asset_count as usize {
            return Err(invalid(format!(
                "MOLDPAK1 index asset count {asset_dir_count} does not match header asset_count {}",
                header.asset_count
            )));
        }
        let mut assets = Vec::with_capacity(asset_dir_count);
        for i in 0..asset_dir_count {
            let name = self.read_str("index asset name")?;
            let byte_offset = self.read_u64()?;
            let byte_len = self.read_u64()?;
            assets.push(PackEntryRef {
                name,
                index: i as u32,
                byte_offset,
                byte_len,
            });
        }

        let scene_dir_count = self.read_count(MAX_SCENES, MIN_DIR_ENTRY_BYTES, "index scenes")?;
        if scene_dir_count != header.scene_count as usize {
            return Err(invalid(format!(
                "MOLDPAK1 index scene count {scene_dir_count} does not match header scene_count {}",
                header.scene_count
            )));
        }
        let mut scenes = Vec::with_capacity(scene_dir_count);
        for i in 0..scene_dir_count {
            let name = self.read_str("index scene name")?;
            let byte_offset = self.read_u64()?;
            let byte_len = self.read_u64()?;
            scenes.push(PackEntryRef {
                name,
                index: i as u32,
                byte_offset,
                byte_len,
            });
        }

        let data_start = self.pos as u64;
        let total_len = total_bytes as u64;
        let mut prev_end = data_start;

        for entry in &assets {
            if entry.byte_offset < data_start {
                return Err(invalid(format!(
                    "MOLDPAK1 index asset '{}' byte_offset {} precedes payload start {data_start}",
                    entry.name, entry.byte_offset
                )));
            }
            if entry.byte_offset < prev_end {
                return Err(invalid(format!(
                    "MOLDPAK1 index asset '{}' byte_offset {} overlaps previous entry end {prev_end}",
                    entry.name, entry.byte_offset
                )));
            }
            if entry.byte_len < MIN_ASSET_BYTES as u64 {
                return Err(invalid(format!(
                    "MOLDPAK1 index asset '{}' byte_len {} is smaller than minimum record size {MIN_ASSET_BYTES}",
                    entry.name, entry.byte_len
                )));
            }
            let end = entry
                .byte_offset
                .checked_add(entry.byte_len)
                .ok_or_else(|| {
                    invalid(format!(
                        "MOLDPAK1 index asset '{}' byte range overflow",
                        entry.name
                    ))
                })?;
            if end > total_len {
                return Err(invalid(format!(
                    "MOLDPAK1 index asset '{}' range {}..{end} exceeds buffer length {total_len}",
                    entry.name, entry.byte_offset
                )));
            }
            prev_end = end;
        }

        for entry in &scenes {
            if entry.byte_offset < data_start {
                return Err(invalid(format!(
                    "MOLDPAK1 index scene '{}' byte_offset {} precedes payload start {data_start}",
                    entry.name, entry.byte_offset
                )));
            }
            if entry.byte_offset < prev_end {
                return Err(invalid(format!(
                    "MOLDPAK1 index scene '{}' byte_offset {} overlaps previous entry end {prev_end}",
                    entry.name, entry.byte_offset
                )));
            }
            if entry.byte_len < MIN_SCENE_BYTES as u64 {
                return Err(invalid(format!(
                    "MOLDPAK1 index scene '{}' byte_len {} is smaller than minimum record size {MIN_SCENE_BYTES}",
                    entry.name, entry.byte_len
                )));
            }
            let end = entry
                .byte_offset
                .checked_add(entry.byte_len)
                .ok_or_else(|| {
                    invalid(format!(
                        "MOLDPAK1 index scene '{}' byte range overflow",
                        entry.name
                    ))
                })?;
            if end > total_len {
                return Err(invalid(format!(
                    "MOLDPAK1 index scene '{}' range {}..{end} exceeds buffer length {total_len}",
                    entry.name, entry.byte_offset
                )));
            }
            prev_end = end;
        }

        Ok(MoldPackIndex {
            header,
            assets,
            scenes,
        })
    }
}

fn entry_slice<'a>(
    bytes: &'a [u8],
    entry: &PackEntryRef,
    kind: &str,
) -> Result<&'a [u8], ModelError> {
    let start = usize::try_from(entry.byte_offset).map_err(|_| {
        invalid(format!(
            "MOLDPAK1 {kind} '{}' byte_offset exceeds usize",
            entry.name
        ))
    })?;
    let len = usize::try_from(entry.byte_len).map_err(|_| {
        invalid(format!(
            "MOLDPAK1 {kind} '{}' byte_len exceeds usize",
            entry.name
        ))
    })?;
    let end = start.checked_add(len).ok_or_else(|| {
        invalid(format!(
            "MOLDPAK1 {kind} '{}' byte range overflow",
            entry.name
        ))
    })?;
    bytes.get(start..end).ok_or_else(|| {
        invalid(format!(
            "MOLDPAK1 {kind} '{}' range {start}..{end} out of bounds ({})",
            entry.name,
            bytes.len()
        ))
    })
}

fn estimate_opt_str_bytes(value: Option<&str>) -> usize {
    match value {
        None => 1,
        Some(s) => 5usize.saturating_add(s.len()),
    }
}

fn estimate_opt_tex_ref_bytes(tex: Option<&TextureReference>) -> usize {
    match tex {
        None => 1,
        Some(t) => 9usize.saturating_add(t.uri.len()),
    }
}

fn estimate_material_bytes(mat: &Material) -> usize {
    let mut size = estimate_opt_str_bytes(mat.name.as_deref());
    size = size.saturating_add(42);
    size = size.saturating_add(if mat.normal_scale.is_some() { 5 } else { 1 });
    size = size.saturating_add(if mat.occlusion_strength.is_some() {
        5
    } else {
        1
    });
    size = size.saturating_add(estimate_opt_tex_ref_bytes(mat.base_color_texture.as_ref()));
    size = size.saturating_add(estimate_opt_tex_ref_bytes(
        mat.metallic_roughness_texture.as_ref(),
    ));
    size = size.saturating_add(estimate_opt_tex_ref_bytes(mat.normal_texture.as_ref()));
    size = size.saturating_add(estimate_opt_tex_ref_bytes(mat.occlusion_texture.as_ref()));
    size
}

fn estimate_mesh_bytes(mesh: &PackMesh) -> usize {
    let mut size = 8usize.saturating_add(mesh.name.len());
    size = size.saturating_add(4usize.saturating_add(mesh.positions.len().saturating_mul(12)));
    size = size.saturating_add(4usize.saturating_add(mesh.normals.len().saturating_mul(12)));
    size = size.saturating_add(4usize.saturating_add(mesh.uvs.len().saturating_mul(8)));
    size = size.saturating_add(4usize.saturating_add(mesh.tangents.len().saturating_mul(16)));
    size = size.saturating_add(4usize.saturating_add(mesh.colors.len().saturating_mul(16)));
    size = size.saturating_add(4usize.saturating_add(mesh.indices.len().saturating_mul(4)));
    size = size.saturating_add(4usize.saturating_add(mesh.submeshes.len().saturating_mul(16)));
    size.saturating_add(32)
}

fn estimate_collider_bytes(collider: &PackCollider) -> usize {
    let mut size = 8usize
        .saturating_add(collider.name.len())
        .saturating_add(collider.kind.len());
    size = size.saturating_add(4usize.saturating_add(collider.positions.len().saturating_mul(12)));
    size = size.saturating_add(4usize.saturating_add(collider.normals.len().saturating_mul(12)));
    size = size.saturating_add(4usize.saturating_add(collider.indices.len().saturating_mul(4)));
    size.saturating_add(24)
}

fn estimate_clip_bytes(clip: &Clip) -> usize {
    let mut size = 8usize.saturating_add(clip.name.len());
    for key in &clip.keys {
        size = size.saturating_add(12);
        size = size.saturating_add(key.pose.local_transforms.len().saturating_mul(48));
        for morph_name in key.pose.morph_weights.keys() {
            size = size.saturating_add(8usize.saturating_add(morph_name.len()));
        }
    }
    size
}

fn estimate_skin_bytes(skin: &PackSkin, extended_skin: bool) -> usize {
    let mut size = 4usize;
    for bone in &skin.bones {
        size = size.saturating_add(120usize.saturating_add(bone.name.len()));
        size = size.saturating_add(if bone.parent.is_some() { 5 } else { 1 });
    }
    size = size.saturating_add(4usize.saturating_add(skin.joints.len().saturating_mul(8)));
    size = size.saturating_add(4usize.saturating_add(skin.weights.len().saturating_mul(16)));
    size = size.saturating_add(4);
    for target in &skin.morph_targets {
        size = size.saturating_add(12usize.saturating_add(target.name.len()));
        size = size.saturating_add(target.position_deltas.len().saturating_mul(12));
        size = size.saturating_add(target.normal_deltas.len().saturating_mul(12));
    }
    size = size.saturating_add(4);
    for clip in &skin.clips {
        size = size.saturating_add(estimate_clip_bytes(clip));
    }
    if extended_skin {
        size = size.saturating_add(4);
        for cap in &skin.ragdoll_capsules {
            size = size.saturating_add(61usize.saturating_add(cap.bone_name.len()));
            size = size.saturating_add(if cap.parent_bone.is_some() { 5 } else { 1 });
        }
        size = size.saturating_add(4);
        for socket in &skin.sockets {
            size = size.saturating_add(
                40usize
                    .saturating_add(socket.name.len())
                    .saturating_add(socket.bone_name.len()),
            );
        }
    }
    size
}

fn estimate_asset_encoded_bytes(asset: &PackAsset, extended_skin: bool) -> usize {
    let mut size = 4usize.saturating_add(asset.name.len());
    size = size.saturating_add(4);
    for mat in &asset.materials {
        size = size.saturating_add(estimate_material_bytes(mat));
    }
    size = size.saturating_add(4);
    for tex in &asset.textures {
        size = size.saturating_add(
            8usize
                .saturating_add(tex.uri.len())
                .saturating_add(tex.png_bytes.len()),
        );
    }
    size = size.saturating_add(4);
    for lod in &asset.lods {
        size = size.saturating_add(estimate_mesh_bytes(lod));
    }
    size = size.saturating_add(4);
    for collider in &asset.colliders {
        size = size.saturating_add(estimate_collider_bytes(collider));
    }
    size = size.saturating_add(1);
    if let Some(skin) = &asset.skin {
        size = size.saturating_add(estimate_skin_bytes(skin, extended_skin));
    }
    size
}

fn estimate_scene_encoded_bytes(scene: &PackScene) -> usize {
    let mut size = 32usize.saturating_add(scene.name.len());
    for inst in &scene.instances {
        size = size.saturating_add(
            116usize
                .saturating_add(inst.name.len())
                .saturating_add(inst.prototype.len())
                .saturating_add(inst.layer.len()),
        );
    }
    size
}

fn encode_assets_sequential(
    assets: &[PackAsset],
    extended_skin: bool,
) -> Result<Vec<Vec<u8>>, ModelError> {
    let mut encoded = Vec::with_capacity(assets.len());
    for asset in assets {
        let mut entry_buf = Vec::with_capacity(estimate_asset_encoded_bytes(asset, extended_skin));
        write_asset(&mut entry_buf, asset, extended_skin)?;
        encoded.push(entry_buf);
    }
    Ok(encoded)
}

fn encode_assets_parallel(
    assets: &[PackAsset],
    extended_skin: bool,
) -> Result<Vec<Vec<u8>>, ModelError> {
    let workers = std::thread::available_parallelism()
        .map_or(1, usize::from)
        .min(assets.len())
        .min(8);
    if assets.len() < 2 || workers <= 1 {
        return encode_assets_sequential(assets, extended_skin);
    }
    let chunk_size = assets.len().div_ceil(workers);
    let mut chunks = assets.chunks(chunk_size);
    let first_chunk = chunks.next().unwrap_or(&[]);
    let (first_res, rest_results) = std::thread::scope(|scope| {
        let handles: Vec<_> = chunks
            .map(|chunk| scope.spawn(move || encode_assets_sequential(chunk, extended_skin)))
            .collect();
        let first = encode_assets_sequential(first_chunk, extended_skin);
        let rest: Vec<_> = handles
            .into_iter()
            .map(|h| h.join().expect("MOLDPAK1 asset encoder worker panicked"))
            .collect();
        (first, rest)
    });
    let mut out = Vec::with_capacity(assets.len());
    out.extend(first_res?);
    for res in rest_results {
        out.extend(res?);
    }
    Ok(out)
}

fn encode_scenes_preallocated(scenes: &[PackScene]) -> Result<(Vec<Vec<u8>>, usize), ModelError> {
    let mut encoded_scenes = Vec::with_capacity(scenes.len());
    let mut total_scene_bytes = 0usize;
    for scene in scenes {
        let mut entry_buf = Vec::with_capacity(estimate_scene_encoded_bytes(scene));
        write_scene(&mut entry_buf, scene)?;
        total_scene_bytes = total_scene_bytes
            .checked_add(entry_buf.len())
            .ok_or_else(|| invalid("MOLDPAK1 scene payload byte length overflow"))?;
        encoded_scenes.push(entry_buf);
    }
    Ok((encoded_scenes, total_scene_bytes))
}

impl MoldPack {
    fn has_extended_skin(&self) -> bool {
        self.assets.iter().any(|a| {
            a.skin
                .as_ref()
                .is_some_and(|s| !s.ragdoll_capsules.is_empty() || !s.sockets.is_empty())
        })
    }

    fn assemble_indexed_bytes(
        &self,
        asset_count: u32,
        scene_count: u32,
        extended_skin: bool,
        encoded_assets: Vec<Vec<u8>>,
        encoded_scenes: Vec<Vec<u8>>,
        total_scene_bytes: usize,
    ) -> Result<Vec<u8>, ModelError> {
        let mut total_asset_bytes = 0usize;
        for entry_buf in &encoded_assets {
            total_asset_bytes = total_asset_bytes
                .checked_add(entry_buf.len())
                .ok_or_else(|| invalid("MOLDPAK1 asset payload byte length overflow"))?;
        }

        let mut dir_len = 4usize; // asset_dir_count: u32
        for asset in &self.assets {
            let name_len =
                check_len(asset.name.len(), MAX_STRING_BYTES, "index asset name")? as usize;
            dir_len = dir_len
                .checked_add(4 + name_len + 8 + 8)
                .ok_or_else(|| invalid("MOLDPAK1 directory length overflow"))?;
        }
        dir_len = dir_len
            .checked_add(4) // scene_dir_count: u32
            .ok_or_else(|| invalid("MOLDPAK1 directory length overflow"))?;
        for scene in &self.scenes {
            let name_len =
                check_len(scene.name.len(), MAX_STRING_BYTES, "index scene name")? as usize;
            dir_len = dir_len
                .checked_add(4 + name_len + 8 + 8)
                .ok_or_else(|| invalid("MOLDPAK1 directory length overflow"))?;
        }

        let data_start = MOLDPAK_HEADER_BYTES
            .checked_add(dir_len)
            .ok_or_else(|| invalid("MOLDPAK1 data start overflow"))?;
        let total_size = data_start
            .checked_add(total_asset_bytes)
            .and_then(|v| v.checked_add(total_scene_bytes))
            .ok_or_else(|| invalid("MOLDPAK1 total buffer size overflow"))?;

        let flags = MOLDPAK_FLAG_INDEXED
            | if extended_skin {
                MOLDPAK_FLAG_EXTENDED_SKIN
            } else {
                0
            };
        let mut buf = Vec::with_capacity(total_size);
        // 32-byte header: magic (8), version (4), flags (4), asset_count (4),
        // scene_count (4), content_hash placeholder (8).
        buf.extend_from_slice(MOLDPAK_MAGIC);
        write_u32(&mut buf, MOLDPAK_VERSION);
        write_u32(&mut buf, flags);
        write_u32(&mut buf, asset_count);
        write_u32(&mut buf, scene_count);
        write_u64(&mut buf, 0);
        debug_assert_eq!(buf.len(), MOLDPAK_HEADER_BYTES);

        let mut cursor = data_start as u64;
        write_u32(&mut buf, asset_count);
        for (asset, encoded) in self.assets.iter().zip(&encoded_assets) {
            let entry_len = encoded.len() as u64;
            write_str(&mut buf, &asset.name, "index asset name")?;
            write_u64(&mut buf, cursor);
            write_u64(&mut buf, entry_len);
            cursor += entry_len;
        }
        write_u32(&mut buf, scene_count);
        for (scene, encoded) in self.scenes.iter().zip(&encoded_scenes) {
            let entry_len = encoded.len() as u64;
            write_str(&mut buf, &scene.name, "index scene name")?;
            write_u64(&mut buf, cursor);
            write_u64(&mut buf, entry_len);
            cursor += entry_len;
        }
        debug_assert_eq!(buf.len(), data_start);

        for encoded in &encoded_assets {
            buf.extend_from_slice(encoded);
        }
        for encoded in &encoded_scenes {
            buf.extend_from_slice(encoded);
        }
        debug_assert_eq!(buf.len(), total_size);

        let content_hash = fnv1a64(&buf[MOLDPAK_HEADER_BYTES..]);
        buf[24..32].copy_from_slice(&content_hash.to_le_bytes());
        Ok(buf)
    }

    fn assemble_unindexed_bytes(
        asset_count: u32,
        scene_count: u32,
        extended_skin: bool,
        encoded_assets: Vec<Vec<u8>>,
        encoded_scenes: Vec<Vec<u8>>,
        total_scene_bytes: usize,
    ) -> Result<Vec<u8>, ModelError> {
        let mut total_asset_bytes = 0usize;
        for entry_buf in &encoded_assets {
            total_asset_bytes = total_asset_bytes
                .checked_add(entry_buf.len())
                .ok_or_else(|| invalid("MOLDPAK1 asset payload byte length overflow"))?;
        }
        let total_size = MOLDPAK_HEADER_BYTES
            .checked_add(total_asset_bytes)
            .and_then(|v| v.checked_add(total_scene_bytes))
            .ok_or_else(|| invalid("MOLDPAK1 total buffer size overflow"))?;

        let flags = if extended_skin {
            MOLDPAK_FLAG_EXTENDED_SKIN
        } else {
            0
        };
        let mut buf = Vec::with_capacity(total_size);
        buf.extend_from_slice(MOLDPAK_MAGIC);
        write_u32(&mut buf, MOLDPAK_VERSION);
        write_u32(&mut buf, flags);
        write_u32(&mut buf, asset_count);
        write_u32(&mut buf, scene_count);
        write_u64(&mut buf, 0);
        debug_assert_eq!(buf.len(), MOLDPAK_HEADER_BYTES);

        for encoded in &encoded_assets {
            buf.extend_from_slice(encoded);
        }
        for encoded in &encoded_scenes {
            buf.extend_from_slice(encoded);
        }
        debug_assert_eq!(buf.len(), total_size);

        let content_hash = fnv1a64(&buf[MOLDPAK_HEADER_BYTES..]);
        buf[24..32].copy_from_slice(&content_hash.to_le_bytes());
        Ok(buf)
    }

    /// Encode this pack into a deterministic little-endian `MOLDPAK1` binary buffer
    /// with the `MOLDPAK_FLAG_INDEXED` directory for O(1) lazy asset/scene loading.
    pub fn to_bytes(&self) -> Result<Vec<u8>, ModelError> {
        let asset_count = check_len(self.assets.len(), MAX_ASSETS, "assets")?;
        let scene_count = check_len(self.scenes.len(), MAX_SCENES, "scenes")?;
        let extended_skin = self.has_extended_skin();
        let encoded_assets = encode_assets_parallel(&self.assets, extended_skin)?;
        let (encoded_scenes, total_scene_bytes) = encode_scenes_preallocated(&self.scenes)?;
        self.assemble_indexed_bytes(
            asset_count,
            scene_count,
            extended_skin,
            encoded_assets,
            encoded_scenes,
            total_scene_bytes,
        )
    }

    /// Encode this pack in legacy unindexed v1 (`flags == 0`, or `MOLDPAK_FLAG_EXTENDED_SKIN`
    /// when ragdoll capsules or sockets are present) format.
    pub fn to_bytes_unindexed(&self) -> Result<Vec<u8>, ModelError> {
        let asset_count = check_len(self.assets.len(), MAX_ASSETS, "assets")?;
        let scene_count = check_len(self.scenes.len(), MAX_SCENES, "scenes")?;
        let extended_skin = self.has_extended_skin();
        let encoded_assets = encode_assets_parallel(&self.assets, extended_skin)?;
        let (encoded_scenes, total_scene_bytes) = encode_scenes_preallocated(&self.scenes)?;
        Self::assemble_unindexed_bytes(
            asset_count,
            scene_count,
            extended_skin,
            encoded_assets,
            encoded_scenes,
            total_scene_bytes,
        )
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

    /// Validate the 32-byte `MOLDPAK1` header and verify the FNV-1a64 checksum over `&bytes[32..]`.
    pub fn verify_checksum(bytes: &[u8]) -> Result<MoldPackHeader, ModelError> {
        let header = Self::inspect_header(bytes)?;
        let actual_hash = fnv1a64(&bytes[MOLDPAK_HEADER_BYTES..]);
        if actual_hash != header.content_hash {
            return Err(invalid(format!(
                "MOLDPAK1 payload checksum mismatch: header={:#018x}, computed={:#018x}",
                header.content_hash, actual_hash
            )));
        }
        Ok(header)
    }

    /// Parse ONLY the 32-byte header and directory table without decoding any mesh or PNG data.
    pub fn inspect_index(bytes: &[u8]) -> Result<MoldPackIndex, ModelError> {
        let header = Self::inspect_header(bytes)?;
        if header.flags & !MOLDPAK_KNOWN_FLAGS != 0 {
            return Err(invalid(format!(
                "unsupported MOLDPAK1 header flags: {:#x}",
                header.flags
            )));
        }
        if header.flags & MOLDPAK_FLAG_INDEXED == 0 {
            return Err(invalid(
                "MOLDPAK1 pack is unindexed (v1 flags=0); use MoldPack::from_bytes to decode",
            ));
        }
        let mut reader = Reader::new(bytes, MOLDPAK_HEADER_BYTES);
        reader.read_directory(header, bytes.len())
    }

    /// Decode ONLY the single [`PackAsset`] at `index` using the indexed directory.
    pub fn load_asset_by_index(bytes: &[u8], index: usize) -> Result<PackAsset, ModelError> {
        let idx = Self::inspect_index(bytes)?;
        let extended_skin = (idx.header.flags & MOLDPAK_FLAG_EXTENDED_SKIN) != 0;
        let entry = idx.assets.get(index).ok_or_else(|| {
            invalid(format!(
                "MOLDPAK1 asset index {index} out of bounds (asset_count={})",
                idx.assets.len()
            ))
        })?;
        let slice = entry_slice(bytes, entry, "asset")?;
        let mut reader = Reader::new(slice, 0);
        let asset = reader.read_asset(extended_skin)?;
        if reader.pos != slice.len() {
            return Err(invalid(format!(
                "MOLDPAK1 asset '{}' decoded {} bytes, expected exact directory byte_len {}",
                entry.name,
                reader.pos,
                slice.len()
            )));
        }
        if asset.name != entry.name {
            return Err(invalid(format!(
                "MOLDPAK1 asset directory name '{}' does not match decoded record name '{}'",
                entry.name, asset.name
            )));
        }
        Ok(asset)
    }

    /// Decode ONLY the single [`PackAsset`] matching exact `name` using the indexed directory.
    pub fn load_asset_by_name(bytes: &[u8], name: &str) -> Result<PackAsset, ModelError> {
        let idx = Self::inspect_index(bytes)?;
        let extended_skin = (idx.header.flags & MOLDPAK_FLAG_EXTENDED_SKIN) != 0;
        let entry = idx
            .assets
            .iter()
            .find(|e| e.name == name)
            .ok_or_else(|| invalid(format!("MOLDPAK1 asset '{name}' not found in index")))?;
        let slice = entry_slice(bytes, entry, "asset")?;
        let mut reader = Reader::new(slice, 0);
        let asset = reader.read_asset(extended_skin)?;
        if reader.pos != slice.len() {
            return Err(invalid(format!(
                "MOLDPAK1 asset '{}' decoded {} bytes, expected exact directory byte_len {}",
                entry.name,
                reader.pos,
                slice.len()
            )));
        }
        if asset.name != entry.name {
            return Err(invalid(format!(
                "MOLDPAK1 asset directory name '{}' does not match decoded record name '{}'",
                entry.name, asset.name
            )));
        }
        Ok(asset)
    }

    /// Decode ONLY the single [`PackScene`] matching exact `name` using the indexed directory.
    pub fn load_scene_by_name(bytes: &[u8], name: &str) -> Result<PackScene, ModelError> {
        let idx = Self::inspect_index(bytes)?;
        let entry = idx
            .scenes
            .iter()
            .find(|e| e.name == name)
            .ok_or_else(|| invalid(format!("MOLDPAK1 scene '{name}' not found in index")))?;
        let slice = entry_slice(bytes, entry, "scene")?;
        let mut reader = Reader::new(slice, 0);
        let scene = reader.read_scene()?;
        if reader.pos != slice.len() {
            return Err(invalid(format!(
                "MOLDPAK1 scene '{}' decoded {} bytes, expected exact directory byte_len {}",
                entry.name,
                reader.pos,
                slice.len()
            )));
        }
        if scene.name != entry.name {
            return Err(invalid(format!(
                "MOLDPAK1 scene directory name '{}' does not match decoded record name '{}'",
                entry.name, scene.name
            )));
        }
        Ok(scene)
    }

    /// Verify checksum and decode a `MOLDPAK1` binary buffer without allocating unbounded buffers.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, ModelError> {
        let header = Self::verify_checksum(bytes)?;
        if header.flags & !MOLDPAK_KNOWN_FLAGS != 0 {
            return Err(invalid(format!(
                "unsupported MOLDPAK1 header flags: {:#x}",
                header.flags
            )));
        }
        let extended_skin = (header.flags & MOLDPAK_FLAG_EXTENDED_SKIN) != 0;

        let mut reader = Reader::new(bytes, MOLDPAK_HEADER_BYTES);
        let index = if header.flags & MOLDPAK_FLAG_INDEXED != 0 {
            Some(reader.read_directory(header, bytes.len())?)
        } else {
            None
        };

        let asset_count = reader.check_count(
            header.asset_count as usize,
            MAX_ASSETS,
            MIN_ASSET_BYTES,
            "assets",
        )?;
        let mut assets = Vec::with_capacity(asset_count);
        for i in 0..asset_count {
            let start_pos = reader.pos as u64;
            let asset = reader.read_asset(extended_skin)?;
            if let Some(idx) = &index {
                let entry = &idx.assets[i];
                let expected_end = entry.byte_offset + entry.byte_len;
                if start_pos != entry.byte_offset || reader.pos as u64 != expected_end {
                    return Err(invalid(format!(
                        "MOLDPAK1 asset '{}' bounds mismatch: decoded {}..{}, index {}..{expected_end}",
                        entry.name, start_pos, reader.pos, entry.byte_offset
                    )));
                }
                if asset.name != entry.name {
                    return Err(invalid(format!(
                        "MOLDPAK1 asset directory name '{}' does not match record name '{}'",
                        entry.name, asset.name
                    )));
                }
            }
            assets.push(asset);
        }

        let scene_count = reader.check_count(
            header.scene_count as usize,
            MAX_SCENES,
            MIN_SCENE_BYTES,
            "scenes",
        )?;
        let mut scenes = Vec::with_capacity(scene_count);
        for i in 0..scene_count {
            let start_pos = reader.pos as u64;
            let scene = reader.read_scene()?;
            if let Some(idx) = &index {
                let entry = &idx.scenes[i];
                let expected_end = entry.byte_offset + entry.byte_len;
                if start_pos != entry.byte_offset || reader.pos as u64 != expected_end {
                    return Err(invalid(format!(
                        "MOLDPAK1 scene '{}' bounds mismatch: decoded {}..{}, index {}..{expected_end}",
                        entry.name, start_pos, reader.pos, entry.byte_offset
                    )));
                }
                if scene.name != entry.name {
                    return Err(invalid(format!(
                        "MOLDPAK1 scene directory name '{}' does not match record name '{}'",
                        entry.name, scene.name
                    )));
                }
            }
            scenes.push(scene);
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

fn evaluate_single_morph_corner_normals(
    ctx: &character_skin::DeformContext,
    def: &Definition,
    rest_tri_normal_lens: &[f64],
    target_name: &str,
    snapshot: &mut Option<PolyMesh>,
) -> Result<Vec<[[f32; 3]; 3]>, ModelError> {
    let unit_pose = Pose {
        morph_weights: BTreeMap::from([(target_name.to_owned(), 1.0)]),
        ..Pose::default()
    };
    let (positions, _) = ctx.deform_positions_only(def, &unit_pose)?;
    let triangles = &ctx.triangulation().mesh.triangles;
    let any_collapsed = triangles
        .iter()
        .zip(rest_tri_normal_lens)
        .any(|(tri, &rlen)| {
            let p0 = positions[tri[0] as usize].map(f64::from);
            let p1 = positions[tri[1] as usize].map(f64::from);
            let p2 = positions[tri[2] as usize].map(f64::from);
            let e1 = [p1[0] - p0[0], p1[1] - p0[1], p1[2] - p0[2]];
            let e2 = [p2[0] - p0[0], p2[1] - p0[1], p2[2] - p0[2]];
            let pn = crate::cross(e1, e2);
            let plen = crate::dot(pn, pn).sqrt();
            plen <= rlen * 1e-10
        });
    let scratch = snapshot.get_or_insert_with(|| ctx.clone_snapshot_template());
    if !any_collapsed {
        for ((_, dst), &pos) in scratch.vertices.iter_mut().zip(&positions) {
            *dst = pos;
        }
        if let Ok(ns) = crate::shading::corner_normals(scratch) {
            return Ok(ns);
        }
    }
    let (_, ns, _, _) = ctx.evaluate_pose_core_with_scratch(def, &unit_pose, true, scratch)?;
    Ok(ns)
}

#[allow(clippy::type_complexity)]
fn evaluate_morph_normals_from_ctx(
    ctx: &character_skin::DeformContext,
    def: &Definition,
) -> Result<Vec<Vec<[[f32; 3]; 3]>>, ModelError> {
    let morph_count = def.morph_targets.len();
    if morph_count == 0 {
        return Ok(Vec::new());
    }
    let rest_positions = ctx.rest_positions_f64();
    let rest_tri_normal_lens: Vec<f64> = ctx
        .triangulation()
        .mesh
        .triangles
        .iter()
        .map(|tri| {
            let p0 = rest_positions[tri[0] as usize];
            let p1 = rest_positions[tri[1] as usize];
            let p2 = rest_positions[tri[2] as usize];
            let e1 = [p1[0] - p0[0], p1[1] - p0[1], p1[2] - p0[2]];
            let e2 = [p2[0] - p0[0], p2[1] - p0[1], p2[2] - p0[2]];
            let rn = crate::cross(e1, e2);
            crate::dot(rn, rn).sqrt()
        })
        .collect();

    let workers = crate::spatial::cached_parallelism().min(morph_count);
    if workers <= 1 {
        let mut snapshot = None;
        let mut out = Vec::with_capacity(morph_count);
        for target in &def.morph_targets {
            out.push(evaluate_single_morph_corner_normals(
                ctx,
                def,
                &rest_tri_normal_lens,
                &target.name,
                &mut snapshot,
            )?);
        }
        return Ok(out);
    }

    let next_idx = std::sync::atomic::AtomicUsize::new(0);
    let rest_lens_ref = &rest_tri_normal_lens;
    let worker_results: Vec<Vec<(usize, Result<Vec<[[f32; 3]; 3]>, ModelError>)>> =
        std::thread::scope(|scope| {
            let next_ref = &next_idx;
            let mut handles = Vec::with_capacity(workers - 1);
            for _ in 1..workers {
                handles.push(scope.spawn(move || {
                    let mut local = Vec::new();
                    let mut snapshot = None;
                    loop {
                        let m = next_ref.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        if m >= morph_count {
                            break;
                        }
                        let res = evaluate_single_morph_corner_normals(
                            ctx,
                            def,
                            rest_lens_ref,
                            &def.morph_targets[m].name,
                            &mut snapshot,
                        );
                        local.push((m, res));
                    }
                    local
                }));
            }
            let mut main_local = Vec::new();
            let mut snapshot = None;
            loop {
                let m = next_ref.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                if m >= morph_count {
                    break;
                }
                let res = evaluate_single_morph_corner_normals(
                    ctx,
                    def,
                    rest_lens_ref,
                    &def.morph_targets[m].name,
                    &mut snapshot,
                );
                main_local.push((m, res));
            }
            let mut all = Vec::with_capacity(workers);
            all.push(main_local);
            for h in handles {
                all.push(h.join().expect("morph corner-normal worker panicked"));
            }
            all
        });

    let mut slots: Vec<Option<Result<Vec<[[f32; 3]; 3]>, ModelError>>> =
        (0..morph_count).map(|_| None).collect();
    for chunk in worker_results {
        for (m, res) in chunk {
            slots[m] = Some(res);
        }
    }
    let mut out = Vec::with_capacity(morph_count);
    for slot in slots {
        out.push(slot.expect("missing morph normal slot")?);
    }
    Ok(out)
}

/// Internal cross-crate helper for `mold::rig::build_skinned_engine_asset`:
/// computes triangulation + per-morph-target deformed corner normals in parallel
/// using a single `DeformContext` and per-worker scratch snapshots.
#[doc(hidden)]
#[allow(clippy::type_complexity)]
pub fn evaluate_morph_target_corner_normals(
    mesh: &PolyMesh,
    def: &Definition,
) -> Result<
    (
        Vec<[u32; 3]>,
        Vec<FaceId>,
        Vec<[f32; 3]>,
        Vec<Vec<[[f32; 3]; 3]>>,
    ),
    ModelError,
> {
    let ctx = character_skin::DeformContext::new(mesh, def.binding.source_revision, def)?;
    let morph_normals = evaluate_morph_normals_from_ctx(&ctx, def)?;
    let tri = ctx.triangulation();
    Ok((
        tri.mesh.triangles.clone(),
        tri.triangle_faces.clone(),
        tri.mesh.positions.clone(),
        morph_normals,
    ))
}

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

    struct SkinPrep {
        bones: Vec<PackBone>,
        packed_skin: Vec<([u16; 4], [f32; 4])>,
        dense_positions: Vec<Vec<[f32; 3]>>,
        clips: Vec<Clip>,
    }

    let skin_prep = if let Some(def) = skin {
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

        let v_count = mesh.vertices.len();
        let mut dense_positions = Vec::with_capacity(def.morph_targets.len());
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
            dense_positions.push(dense_pos);
        }

        Some(SkinPrep {
            bones,
            packed_skin,
            dense_positions,
            clips: def.clips.clone(),
        })
    } else {
        None
    };

    let has_morphs = skin.is_some_and(|def| !def.morph_targets.is_empty());
    let (normals, face_tris, tri_tangents, morph_normals_vec) = if has_morphs
        && crate::spatial::cached_parallelism() > 1
    {
        let def = skin.expect("skin present when has_morphs");
        let (nt_res, morph_res) = std::thread::scope(|scope| {
            let nt_handle = scope.spawn(|| {
                let (normals, face_tris) =
                    crate::shading::corner_normals_with_face_triangles(mesh)?;
                let tri_tangents =
                    crate::game::export::tangents_with_normals(mesh, &normals, &face_tris)?;
                Ok::<_, ModelError>((normals, face_tris, tri_tangents))
            });
            // Build DeformContext on the main thread so it hits thread-local `audit_reuse`.
            let morph_res =
                character_skin::DeformContext::new(mesh, def.binding.source_revision, def)
                    .and_then(|ctx| evaluate_morph_normals_from_ctx(&ctx, def));
            let nt_res = nt_handle
                .join()
                .expect("MOLDPAK1 normals/tangents worker panicked");
            (nt_res, morph_res)
        });
        let (normals, face_tris, tri_tangents) = nt_res?;
        let morph_normals = morph_res?;
        (normals, face_tris, tri_tangents, morph_normals)
    } else {
        let (normals, face_tris) = crate::shading::corner_normals_with_face_triangles(mesh)?;
        let tri_tangents = crate::game::export::tangents_with_normals(mesh, &normals, &face_tris)?;
        let morph_normals = if let Some(def) = skin
            && !def.morph_targets.is_empty()
        {
            let ctx = character_skin::DeformContext::new(mesh, def.binding.source_revision, def)?;
            evaluate_morph_normals_from_ctx(&ctx, def)?
        } else {
            Vec::new()
        };
        (normals, face_tris, tri_tangents, morph_normals)
    };

    let triangle_count = face_tris.len();

    let mut groups: BTreeMap<u32, Vec<(usize, FaceId, [usize; 3])>> = BTreeMap::new();
    let mut cached_slot: Option<(FaceId, u32)> = None;
    for (tri_idx, (face_id, corners)) in face_tris.into_iter().enumerate() {
        let slot = match cached_slot {
            Some((cid, s)) if cid == face_id => s,
            _ => {
                let s = mesh.faces[&face_id].material;
                cached_slot = Some((face_id, s));
                s
            }
        };
        groups
            .entry(slot)
            .or_default()
            .push((tri_idx, face_id, corners));
    }

    struct SkinBuilder {
        bones: Vec<PackBone>,
        packed_skin: Vec<([u16; 4], [f32; 4])>,
        joints: Vec<[u16; 4]>,
        weights: Vec<[f32; 4]>,
        morph_sources: Vec<MorphSource>,
        morph_targets: Vec<PackMorphTarget>,
        clips: Vec<Clip>,
    }

    let mut skin_builder = if let (Some(def), Some(prep)) = (skin, skin_prep) {
        let mut morph_sources: Vec<MorphSource> = Vec::with_capacity(def.morph_targets.len());
        let mut morph_targets: Vec<PackMorphTarget> = Vec::with_capacity(def.morph_targets.len());
        for ((target, dense_pos), morph_normals) in def
            .morph_targets
            .iter()
            .zip(prep.dense_positions)
            .zip(morph_normals_vec)
        {
            if morph_normals.len() != normals.len() {
                return Err(invalid(format!(
                    "morph target '{}' corner normal count ({}) does not match rest mesh ({})",
                    target.name,
                    morph_normals.len(),
                    normals.len()
                )));
            }
            morph_sources.push((dense_pos, morph_normals));
            morph_targets.push(PackMorphTarget {
                name: target.name.clone(),
                position_deltas: Vec::with_capacity(triangle_count * 2),
                normal_deltas: Vec::with_capacity(triangle_count * 2),
            });
        }

        Some(SkinBuilder {
            bones: prep.bones,
            packed_skin: prep.packed_skin,
            joints: Vec::with_capacity(triangle_count * 2),
            weights: Vec::with_capacity(triangle_count * 2),
            morph_sources,
            morph_targets,
            clips: prep.clips,
        })
    } else {
        None
    };

    let v_lookup = crate::fast_hash::VertexLookup::from_vertices(&mesh.vertices);
    let v_positions: Vec<[f32; 3]> = mesh.vertices.values().copied().collect();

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
        let mut vertex_map =
            crate::fast_hash::map_with_capacity::<PackVertexKey, u32>(tris.len() * 2);
        struct CachedPackFace<'a> {
            id: FaceId,
            face: &'a crate::PolyFace,
            colors: Option<&'a [[f32; 4]]>,
        }
        let mut cached_face: Option<CachedPackFace<'_>> = None;

        for (tri_idx, face_id, corners) in tris {
            let (face, face_colors) = match cached_face {
                Some(ref cf) if cf.id == face_id => (cf.face, cf.colors),
                _ => {
                    let face = &mesh.faces[&face_id];
                    let colors = if has_colors {
                        mesh.game_attributes.colors.get(&face_id).map(Vec::as_slice)
                    } else {
                        None
                    };
                    cached_face = Some(CachedPackFace {
                        id: face_id,
                        face,
                        colors,
                    });
                    (face, colors)
                }
            };
            for (k, corner) in corners.into_iter().enumerate() {
                let vid = face.vertices[corner];
                let v_ord = v_lookup.get(vid).expect("validated face vertex") as usize;
                let pos = v_positions[v_ord];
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
        ragdoll_capsules: Vec::new(),
        sockets: Vec::new(),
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

    let v_lookup = crate::fast_hash::VertexLookup::from_vertices(&mesh.vertices);
    let v_positions: Vec<[f32; 3]> = mesh.vertices.values().copied().collect();

    let mut positions = Vec::with_capacity(tri_count * 2);
    let mut out_normals = Vec::with_capacity(tri_count * 2);
    let mut indices = Vec::with_capacity(tri_count * 3);
    let mut min_b = [f32::INFINITY; 3];
    let mut max_b = [f32::NEG_INFINITY; 3];

    type ColKey = ([u32; 3], [u32; 3]);
    let mut vertex_map = crate::fast_hash::map_with_capacity::<ColKey, u32>(tri_count * 2);
    let mut cached_face: Option<(FaceId, &crate::PolyFace)> = None;

    for (tri_idx, (face_id, corners)) in face_tris.into_iter().enumerate() {
        let face = match cached_face {
            Some((cid, cf)) if cid == face_id => cf,
            _ => {
                let cf = &mesh.faces[&face_id];
                cached_face = Some((face_id, cf));
                cf
            }
        };
        for (k, corner) in corners.into_iter().enumerate() {
            let v_ord = v_lookup
                .get(face.vertices[corner])
                .expect("validated collider vertex") as usize;
            let pos = v_positions[v_ord];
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
    crate::spatial::with_intersection_audit_reuse(|| {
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

        let (extra_lods, pack_colliders) =
            if lods.len() + colliders.len() >= 2 && crate::spatial::cached_parallelism() > 1 {
                let slot_ref = &slot_to_index;
                let (lod_results, col_results) = std::thread::scope(|scope| {
                    let lod_handles: Vec<_> = lods
                        .iter()
                        .map(|(level, lod_mesh, max_dist_err, max_norm_err)| {
                            let level = *level;
                            let max_dist_err = *max_dist_err;
                            let max_norm_err = *max_norm_err;
                            let lod_name = format!("{name}_LOD{level}");
                            scope.spawn(move || {
                                let lod_level = u32::try_from(level)
                                    .map_err(|_| invalid("LOD level exceeds u32"))?;
                                let (pack_lod, _) = build_pack_mesh_and_skin(
                                    lod_name,
                                    lod_level,
                                    lod_mesh,
                                    slot_ref,
                                    max_dist_err,
                                    max_norm_err,
                                    None,
                                )?;
                                Ok::<_, ModelError>(pack_lod)
                            })
                        })
                        .collect();
                    let col_handles: Vec<_> = colliders
                        .iter()
                        .map(|(col_name, kind, col_mesh)| {
                            let col_name = col_name.clone();
                            let kind = kind.clone();
                            scope.spawn(move || build_pack_collider(col_name, kind, col_mesh))
                        })
                        .collect();
                    let lod_results: Vec<_> = lod_handles
                        .into_iter()
                        .map(|h| h.join().expect("MOLDPAK1 LOD worker panicked"))
                        .collect();
                    let col_results: Vec<_> = col_handles
                        .into_iter()
                        .map(|h| h.join().expect("MOLDPAK1 collider worker panicked"))
                        .collect();
                    (lod_results, col_results)
                });
                let mut extra_lods = Vec::with_capacity(lods.len());
                for res in lod_results {
                    extra_lods.push(res?);
                }
                let mut pack_colliders = Vec::with_capacity(colliders.len());
                for res in col_results {
                    pack_colliders.push(res?);
                }
                (extra_lods, pack_colliders)
            } else {
                let mut extra_lods = Vec::with_capacity(lods.len());
                for (level, lod_mesh, max_dist_err, max_norm_err) in lods {
                    let lod_level =
                        u32::try_from(*level).map_err(|_| invalid("LOD level exceeds u32"))?;
                    let (pack_lod, _) = build_pack_mesh_and_skin(
                        format!("{name}_LOD{level}"),
                        lod_level,
                        lod_mesh,
                        &slot_to_index,
                        *max_dist_err,
                        *max_norm_err,
                        None,
                    )?;
                    extra_lods.push(pack_lod);
                }

                let mut pack_colliders = Vec::with_capacity(colliders.len());
                for (col_name, kind, col_mesh) in colliders {
                    pack_colliders.push(build_pack_collider(
                        col_name.clone(),
                        kind.clone(),
                        col_mesh,
                    )?);
                }
                (extra_lods, pack_colliders)
            };

        let mut pack_lods = Vec::with_capacity(1 + extra_lods.len());
        pack_lods.push(lod0_pack);
        pack_lods.extend(extra_lods);

        Ok(PackAsset {
            name: name.to_owned(),
            materials: out_materials,
            textures,
            lods: pack_lods,
            colliders: pack_colliders,
            skin: pack_skin,
        })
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
        assert_eq!(header.flags, MOLDPAK_FLAG_INDEXED);
        assert_eq!(header.asset_count, 2);
        assert_eq!(header.scene_count, 1);
        assert_eq!(header.content_hash, fnv1a64(&bytes[MOLDPAK_HEADER_BYTES..]));
        assert_eq!(MoldPack::verify_checksum(&bytes).unwrap(), header);

        let decoded = MoldPack::from_bytes(&bytes).unwrap();
        assert_eq!(decoded, original);

        let index = MoldPack::inspect_index(&bytes).unwrap();
        assert_eq!(index.header, header);
        assert_eq!(index.assets.len(), 2);
        assert_eq!(index.scenes.len(), 1);
        assert_eq!(index.assets[0].name, "crate_hero");
        assert_eq!(index.assets[0].index, 0);
        assert_eq!(index.assets[1].name, "banner_pole");
        assert_eq!(index.assets[1].index, 1);
        assert_eq!(index.scenes[0].name, "courtyard");
        assert_eq!(index.scenes[0].index, 0);

        assert_eq!(
            MoldPack::load_asset_by_index(&bytes, 0).unwrap(),
            decoded.assets[0]
        );
        assert_eq!(
            MoldPack::load_asset_by_index(&bytes, 1).unwrap(),
            decoded.assets[1]
        );
        assert!(MoldPack::load_asset_by_index(&bytes, 2).is_err());

        assert_eq!(
            MoldPack::load_asset_by_name(&bytes, "crate_hero").unwrap(),
            decoded.assets[0]
        );
        assert_eq!(
            MoldPack::load_asset_by_name(&bytes, "banner_pole").unwrap(),
            decoded.assets[1]
        );
        assert!(MoldPack::load_asset_by_name(&bytes, "missing_asset").is_err());

        assert_eq!(
            MoldPack::load_scene_by_name(&bytes, "courtyard").unwrap(),
            decoded.scenes[0]
        );
        assert!(MoldPack::load_scene_by_name(&bytes, "missing_scene").is_err());
    }

    #[test]
    fn moldpack_unindexed_v1_backwards_compat_and_corrupt_directory_rejection() {
        let mesh = make_box([1.0, 1.0, 1.0], 1);
        let asset = pack_asset_from_mesh(
            "legacy_cube",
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

        // 1. Legacy v1 unindexed (`flags == 0`) decodes identically via `from_bytes`.
        let unindexed = pack.to_bytes_unindexed().unwrap();
        let unindexed_header = MoldPack::inspect_header(&unindexed).unwrap();
        assert_eq!(unindexed_header.flags, 0);
        assert_eq!(
            MoldPack::verify_checksum(&unindexed).unwrap(),
            unindexed_header
        );
        assert_eq!(MoldPack::from_bytes(&unindexed).unwrap(), pack);
        assert!(
            MoldPack::inspect_index(&unindexed).is_err(),
            "inspect_index must reject unindexed v1 packs cleanly"
        );

        // 2. Corrupt directory byte_offset pointing past EOF must be rejected by both
        //    `inspect_index` and `from_bytes` (even with recomputed checksum).
        let indexed = pack.to_bytes().unwrap();
        let mut corrupt_oob = indexed.clone();
        // Directory starts at byte 32: asset_dir_count (4), name_len (4), "legacy_cube" (11),
        // then byte_offset (8) at offset 32 + 4 + 4 + 11 = 51.
        let offset_pos = MOLDPAK_HEADER_BYTES + 4 + 4 + "legacy_cube".len();
        let huge_offset = (corrupt_oob.len() as u64) + 1024;
        corrupt_oob[offset_pos..offset_pos + 8].copy_from_slice(&huge_offset.to_le_bytes());
        let recomputed = fnv1a64(&corrupt_oob[MOLDPAK_HEADER_BYTES..]);
        corrupt_oob[24..32].copy_from_slice(&recomputed.to_le_bytes());

        assert!(MoldPack::inspect_index(&corrupt_oob).is_err());
        assert!(MoldPack::load_asset_by_index(&corrupt_oob, 0).is_err());
        assert!(MoldPack::from_bytes(&corrupt_oob).is_err());

        // 3. Unknown header flag bits must be rejected.
        let mut bad_flags = indexed;
        bad_flags[12..16].copy_from_slice(&(MOLDPAK_FLAG_INDEXED | 0x8000).to_le_bytes());
        assert!(MoldPack::inspect_index(&bad_flags).is_err());
        assert!(MoldPack::from_bytes(&bad_flags).is_err());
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

    #[test]
    fn moldpack_parallel_encoding_is_bit_exact_with_sequential_for_four_assets() {
        let mut assets = Vec::with_capacity(4);
        for i in 0..4usize {
            let mut lod0 = make_box(
                [1.0 + 0.2 * i as f32, 0.8 + 0.1 * i as f32, 1.2],
                if i.is_multiple_of(2) { 2 } else { 3 },
            );
            if i.is_multiple_of(2) {
                for (&face_id, face) in &lod0.faces {
                    let colors = vec![[0.25 * (i + 1) as f32, 0.5, 0.75, 1.0]; face.vertices.len()];
                    lod0.game_attributes.colors.insert(face_id, colors);
                }
            }
            let lod1 = make_box([1.0 + 0.2 * i as f32, 0.8 + 0.1 * i as f32, 1.2], 1);
            let mut textures = EmbeddedTextures::new();
            textures.insert(
                format!("asset_{i}_albedo.png"),
                make_test_png([50 * (i as u8 + 1), 120, 180, 255]),
            );
            let mut materials = BTreeMap::new();
            materials.insert(
                0,
                Material {
                    name: Some(format!("mat_{i}")),
                    base_color: [0.2 * (i + 1) as f32, 0.5, 0.6, 1.0],
                    base_color_texture: Some(TextureReference {
                        uri: format!("asset_{i}_albedo.png"),
                        tex_coord: 0,
                    }),
                    ..Default::default()
                },
            );
            let asset = pack_asset_from_mesh(
                &format!("prop_{i}"),
                &lod0,
                &[(1, lod1, 0.01 * (i + 1) as f32, 2.0)],
                &[(
                    format!("col_{i}"),
                    "convex_hull".into(),
                    make_box([1.1, 0.9, 1.25], 1),
                )],
                &materials,
                &textures,
                None,
            )
            .unwrap();
            // Verify capacity estimator matches actual encoded byte length exactly.
            let mut check_buf = Vec::new();
            write_asset(&mut check_buf, &asset, false).unwrap();
            assert_eq!(
                estimate_asset_encoded_bytes(&asset, false),
                check_buf.len(),
                "exact capacity estimate mismatch for asset {i}"
            );
            assets.push(asset);
        }

        let pack = MoldPack {
            assets,
            scenes: vec![PackScene {
                name: "yard".into(),
                bounds: ([-4.0, -4.0, 0.0], [4.0, 4.0, 2.0]),
                instances: vec![PackSceneInstance {
                    name: "inst_0".into(),
                    prototype: "prop_0".into(),
                    layer: "props".into(),
                    translation: [1.0, 2.0, 0.0],
                    rotation_quat: [0.0, 0.0, 0.0, 1.0],
                    scale: [1.0, 1.0, 1.0],
                    matrix: [
                        1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 1.0, 2.0, 0.0,
                        1.0,
                    ],
                }],
            }],
        };

        let asset_count = check_len(pack.assets.len(), MAX_ASSETS, "assets").unwrap();
        let scene_count = check_len(pack.scenes.len(), MAX_SCENES, "scenes").unwrap();
        let seq_assets = encode_assets_sequential(&pack.assets, false).unwrap();
        let (seq_scenes, seq_scene_bytes) = encode_scenes_preallocated(&pack.scenes).unwrap();

        let seq_indexed = pack
            .assemble_indexed_bytes(
                asset_count,
                scene_count,
                false,
                seq_assets.clone(),
                seq_scenes.clone(),
                seq_scene_bytes,
            )
            .unwrap();
        let par_indexed = pack.to_bytes().unwrap();
        assert_eq!(par_indexed, seq_indexed);
        assert_eq!(
            MoldPack::inspect_header(&par_indexed).unwrap().content_hash,
            MoldPack::inspect_header(&seq_indexed).unwrap().content_hash
        );

        let seq_unindexed = MoldPack::assemble_unindexed_bytes(
            asset_count,
            scene_count,
            false,
            seq_assets,
            seq_scenes,
            seq_scene_bytes,
        )
        .unwrap();
        let par_unindexed = pack.to_bytes_unindexed().unwrap();
        assert_eq!(par_unindexed, seq_unindexed);
        assert_eq!(
            MoldPack::inspect_header(&par_unindexed)
                .unwrap()
                .content_hash,
            MoldPack::inspect_header(&seq_unindexed)
                .unwrap()
                .content_hash
        );
    }

    #[test]
    fn moldpack_extended_skin_ragdoll_capsules_and_sockets_roundtrip_and_compat() {
        use crate::character_skin::{RagdollOptions, fit_ragdoll_capsules};

        // Build a 13-bone biped character mesh with skin + clip.
        let char_mesh = make_box([1.4, 0.6, 1.8], 3);
        let bones = preset_bones(&char_mesh, RigPreset::Biped, None).unwrap();
        assert_eq!(bones.len(), 13);
        let mut def = auto_bind(&char_mesh, 1, bones, &AutoSkinOptions::default())
            .unwrap()
            .definition;
        let walk = procedural_clip(&def, AnimationPreset::WalkCycle, 1.0, 0.8, None).unwrap();
        def.clips.push(walk);

        // 1. Legacy skinned pack (empty ragdoll_capsules & sockets) keeps flags == MOLDPAK_FLAG_INDEXED (1).
        let legacy_asset = pack_asset_from_mesh(
            "biped_legacy",
            &char_mesh,
            &[],
            &[],
            &BTreeMap::new(),
            &EmbeddedTextures::new(),
            Some(&def),
        )
        .unwrap();
        let legacy_pack = MoldPack {
            assets: vec![legacy_asset],
            scenes: vec![],
        };
        let legacy_bytes = legacy_pack.to_bytes().unwrap();
        let legacy_header = MoldPack::inspect_header(&legacy_bytes).unwrap();
        assert_eq!(legacy_header.flags, MOLDPAK_FLAG_INDEXED);
        let legacy_decoded = MoldPack::from_bytes(&legacy_bytes).unwrap();
        assert_eq!(legacy_decoded, legacy_pack);
        let legacy_skin = legacy_decoded.assets[0].skin.as_ref().unwrap();
        assert!(legacy_skin.ragdoll_capsules.is_empty());
        assert!(legacy_skin.sockets.is_empty());

        // 2. Extended skinned pack with 13 ragdoll capsules + 4 sockets sets flags == 3.
        let ragdoll = fit_ragdoll_capsules(&char_mesh, &def, &RagdollOptions::default()).unwrap();
        assert_eq!(ragdoll.capsules.len(), 13);
        let pack_capsules: Vec<PackRagdollCapsule> = ragdoll
            .capsules
            .iter()
            .map(PackRagdollCapsule::from_bone_capsule)
            .collect();
        for (orig, packed) in ragdoll.capsules.iter().zip(&pack_capsules) {
            assert_eq!(&packed.to_bone_capsule(), orig);
        }

        let pack_sockets = vec![
            PackSocket {
                name: "hand_r_weapon".into(),
                bone_index: 8,
                bone_name: "forearm_r".into(),
                local_translation: [0.0, 0.04, -0.22],
                local_rotation_quat: [0.0, 0.0, 0.0, 1.0],
            },
            PackSocket {
                name: "hand_l_shield".into(),
                bone_index: 6,
                bone_name: "forearm_l".into(),
                local_translation: [0.0, -0.02, -0.20],
                local_rotation_quat: [0.0, 0.707_106_77, 0.0, 0.707_106_77],
            },
            PackSocket {
                name: "head_helmet".into(),
                bone_index: 4,
                bone_name: "head".into(),
                local_translation: [0.0, 0.0, 0.14],
                local_rotation_quat: [0.0, 0.0, 0.0, 1.0],
            },
            PackSocket {
                name: "chest_cape".into(),
                bone_index: 2,
                bone_name: "chest".into(),
                local_translation: [0.0, -0.15, 0.18],
                local_rotation_quat: [0.0, 0.0, 1.0, 0.0],
            },
        ];

        let mut ext_asset = pack_asset_from_mesh(
            "biped_hero",
            &char_mesh,
            &[],
            &[],
            &BTreeMap::new(),
            &EmbeddedTextures::new(),
            Some(&def),
        )
        .unwrap();
        {
            let skin = ext_asset.skin.as_mut().unwrap();
            skin.ragdoll_capsules = pack_capsules.clone();
            skin.sockets = pack_sockets.clone();
        }
        // Capacity estimator must match encoded size exactly in extended_skin mode.
        let mut check_buf = Vec::new();
        write_asset(&mut check_buf, &ext_asset, true).unwrap();
        assert_eq!(
            estimate_asset_encoded_bytes(&ext_asset, true),
            check_buf.len()
        );

        let ext_pack = MoldPack {
            assets: vec![ext_asset],
            scenes: vec![],
        };
        let ext_bytes = ext_pack.to_bytes().unwrap();
        let ext_header = MoldPack::inspect_header(&ext_bytes).unwrap();
        assert_eq!(
            ext_header.flags,
            MOLDPAK_FLAG_INDEXED | MOLDPAK_FLAG_EXTENDED_SKIN
        );
        assert_eq!(ext_header.flags, 3);

        let decoded_full = MoldPack::from_bytes(&ext_bytes).unwrap();
        assert_eq!(decoded_full, ext_pack);
        let decoded_skin = decoded_full.assets[0].skin.as_ref().unwrap();
        assert_eq!(decoded_skin.ragdoll_capsules.len(), 13);
        assert_eq!(decoded_skin.sockets.len(), 4);
        assert_eq!(decoded_skin.ragdoll_capsules, pack_capsules);
        assert_eq!(decoded_skin.sockets, pack_sockets);

        // Lazy O(1) load_asset_by_name and load_asset_by_index must decode extended skin identically.
        let lazy_named = MoldPack::load_asset_by_name(&ext_bytes, "biped_hero").unwrap();
        assert_eq!(lazy_named, ext_pack.assets[0]);
        let lazy_indexed = MoldPack::load_asset_by_index(&ext_bytes, 0).unwrap();
        assert_eq!(lazy_indexed, ext_pack.assets[0]);

        // Unindexed extended pack sets flags == MOLDPAK_FLAG_EXTENDED_SKIN (2) and roundtrips cleanly.
        let ext_unindexed = ext_pack.to_bytes_unindexed().unwrap();
        assert_eq!(
            MoldPack::inspect_header(&ext_unindexed).unwrap().flags,
            MOLDPAK_FLAG_EXTENDED_SKIN
        );
        assert_eq!(MoldPack::from_bytes(&ext_unindexed).unwrap(), ext_pack);

        // Corrupted checksum in extended payload must be rejected.
        let mut corrupted = ext_bytes.clone();
        let last = corrupted.len() - 1;
        corrupted[last] ^= 0x01;
        assert!(MoldPack::from_bytes(&corrupted).is_err());
    }
}
