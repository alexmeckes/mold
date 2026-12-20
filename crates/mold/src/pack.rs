//! Ergonomic builder and file helpers for zero-parse little-endian `MOLDPAK1` asset & scene packs.
//!
//! Pack static [`EngineAsset`]s (with `LOD0..LODn`, `COLOR_0`, PBR materials, embedded PNG
//! textures, and convex colliders), [`SkinnedEngineAsset`]s (with skeletons, GPU joint/weight
//! streams, dense morph targets, and keyframed clips), and instanced [`EngineScene`]s into a
//! single deterministic `.moldpack` binary file that game engines such as **Kiln** can verify
//! and load directly into GPU buffers without JSON or glTF parsing.

use crate::{
    ColliderMesh, EngineAsset, EngineMesh, EngineScene, RagdollSpec, SkinnedEngineAsset,
    error::Result,
};
use std::{collections::BTreeMap, fs::File, io::Read, path::Path};

pub use mesh_model::moldpack::{
    MOLDPAK_FLAG_EXTENDED_SKIN, MOLDPAK_FLAG_INDEXED, MOLDPAK_HEADER_BYTES, MOLDPAK_MAGIC,
    MOLDPAK_VERSION, MoldPack, MoldPackHeader, MoldPackIndex, PackAsset, PackBone, PackCollider,
    PackEntryRef, PackMesh, PackMorphTarget, PackRagdollCapsule, PackScene, PackSceneInstance,
    PackSkin, PackSocket, PackSubMesh, PackTexture,
};

fn engine_mesh_to_pack(mesh: &EngineMesh) -> PackMesh {
    PackMesh {
        name: mesh.name.clone(),
        lod_level: u32::try_from(mesh.lod_level).unwrap_or(u32::MAX),
        positions: mesh.positions.clone(),
        normals: mesh.normals.clone(),
        uvs: mesh.uvs.clone(),
        tangents: mesh.tangents.clone(),
        colors: mesh.colors.clone(),
        indices: mesh.indices.clone(),
        submeshes: mesh
            .submeshes
            .iter()
            .map(|sm| PackSubMesh {
                material_index: u32::try_from(sm.material_index).unwrap_or(u32::MAX),
                material_slot: sm.material_slot,
                index_offset: sm.index_offset,
                index_count: sm.index_count,
            })
            .collect(),
        bounds: mesh.bounds,
        max_distance_error: mesh.max_distance_error,
        max_normal_error_deg: mesh.max_normal_error_deg,
    }
}

fn collider_mesh_to_pack(collider: &ColliderMesh) -> PackCollider {
    PackCollider {
        name: collider.name.clone(),
        kind: collider.kind.clone(),
        positions: collider.positions.clone(),
        normals: collider.normals.clone(),
        indices: collider.indices.clone(),
        bounds: collider.bounds,
    }
}

fn engine_asset_to_pack(
    asset: &EngineAsset,
    name_override: Option<&str>,
    skin: Option<PackSkin>,
) -> PackAsset {
    // `EmbeddedTextures` is a `BTreeMap<String, Vec<u8>>`, so iteration is deterministically sorted by URI.
    let textures = asset
        .embedded_textures
        .iter()
        .map(|(uri, png_bytes)| PackTexture {
            uri: uri.clone(),
            png_bytes: png_bytes.clone(),
        })
        .collect();

    let mut lods = Vec::with_capacity(1 + asset.lods.len());
    lods.push(engine_mesh_to_pack(&asset.lod0));
    for lod in &asset.lods {
        lods.push(engine_mesh_to_pack(lod));
    }

    let colliders = asset.colliders.iter().map(collider_mesh_to_pack).collect();

    PackAsset {
        name: name_override.unwrap_or(&asset.name).to_owned(),
        materials: asset.materials.clone(),
        textures,
        lods,
        colliders,
        skin,
    }
}

/// Fluent builder for assembling deterministic, self-contained `MOLDPAK1` binary asset packs.
#[derive(Clone, Debug, Default)]
pub struct MoldPackBuilder {
    assets: Vec<PackAsset>,
    asset_indices: BTreeMap<String, usize>,
    scenes: Vec<PackScene>,
}

impl MoldPackBuilder {
    /// Create an empty [`MoldPackBuilder`].
    pub fn new() -> Self {
        Self::default()
    }

    fn upsert_asset(&mut self, pack_asset: PackAsset) {
        if let Some(&existing_idx) = self.asset_indices.get(&pack_asset.name) {
            self.assets[existing_idx] = pack_asset;
        } else {
            let idx = self.assets.len();
            self.asset_indices.insert(pack_asset.name.clone(), idx);
            self.assets.push(pack_asset);
        }
    }

    /// Add (or replace by name) a static [`EngineAsset`] preserving `LOD0..LODn`, `COLOR_0`,
    /// deduplicated PBR materials, embedded PNG textures, and convex colliders.
    pub fn add_asset(&mut self, asset: &EngineAsset) -> &mut Self {
        self.upsert_asset(engine_asset_to_pack(asset, None, None));
        self
    }

    /// Add (or replace by name) a [`SkinnedEngineAsset`] preserving its base [`EngineAsset`]
    /// buffers together with its skeleton, 1:1 vertex `joints`/`weights`, dense morph targets,
    /// and keyframed animation clips.
    pub fn add_skinned_asset(&mut self, skinned: &SkinnedEngineAsset) -> &mut Self {
        self.add_skinned_asset_extended(skinned, None, &[])
    }

    /// Add (or replace by name) a [`SkinnedEngineAsset`] together with optional fitted ragdoll
    /// capsules (`PackRagdollCapsule`) and bone-local attachment sockets (`PackSocket`).
    ///
    /// When `ragdoll` has capsules or `sockets` is non-empty, [`MoldPack::to_bytes`] automatically
    /// sets [`MOLDPAK_FLAG_EXTENDED_SKIN`] in the `MOLDPAK1` header flags.
    pub fn add_skinned_asset_extended(
        &mut self,
        skinned: &SkinnedEngineAsset,
        ragdoll: Option<&RagdollSpec>,
        sockets: &[PackSocket],
    ) -> &mut Self {
        let ragdoll_capsules = ragdoll
            .map(|spec| {
                spec.capsules
                    .iter()
                    .map(PackRagdollCapsule::from_bone_capsule)
                    .collect()
            })
            .unwrap_or_default();
        let skin = PackSkin {
            bones: skinned
                .bones
                .iter()
                .map(|b| PackBone {
                    index: b.index,
                    name: b.name.clone(),
                    parent: b.parent,
                    rest_translation: b.rest_translation,
                    rest_rotation: b.rest_rotation,
                    inverse_bind_matrix: b.inverse_bind_matrix,
                })
                .collect(),
            joints: skinned.joints.clone(),
            weights: skinned.weights.clone(),
            morph_targets: skinned
                .morph_targets
                .iter()
                .map(|mt| PackMorphTarget {
                    name: mt.name.clone(),
                    position_deltas: mt.position_deltas.clone(),
                    normal_deltas: mt.normal_deltas.clone(),
                })
                .collect(),
            clips: skinned.clips.clone(),
            ragdoll_capsules,
            sockets: sockets.to_vec(),
        };
        self.upsert_asset(engine_asset_to_pack(&skinned.asset, None, Some(skin)));
        self
    }

    /// Add an instanced [`EngineScene`] to this pack.
    ///
    /// Any prototype asset referenced by `scene.prototypes` that is not yet present in the pack
    /// (matched by prototype name) is inserted automatically in deterministic sorted order so the
    /// resulting pack is completely self-contained.
    pub fn add_scene(&mut self, scene: &EngineScene) -> &mut Self {
        for (proto_name, proto_asset) in &scene.prototypes {
            if !self.asset_indices.contains_key(proto_name) {
                let pack_asset = engine_asset_to_pack(proto_asset, Some(proto_name), None);
                let idx = self.assets.len();
                self.asset_indices.insert(proto_name.clone(), idx);
                self.assets.push(pack_asset);
            }
        }
        let instances = scene
            .instances
            .iter()
            .map(|inst| PackSceneInstance {
                name: inst.name.clone(),
                prototype: inst.prototype.clone(),
                layer: inst.layer.clone(),
                translation: inst.translation,
                rotation_quat: inst.rotation_quat,
                scale: inst.scale,
                matrix: inst.matrix,
            })
            .collect();
        self.scenes.push(PackScene {
            name: scene.name.clone(),
            bounds: scene.bounds,
            instances,
        });
        self
    }

    /// Add (or replace by name) a pre-built [`PackAsset`] directly.
    pub fn add_pack_asset(&mut self, asset: PackAsset) -> &mut Self {
        self.upsert_asset(asset);
        self
    }

    /// Append a pre-built [`PackScene`] directly.
    pub fn add_pack_scene(&mut self, scene: PackScene) -> &mut Self {
        self.scenes.push(scene);
        self
    }

    /// Merge all assets (upserted by name) and scenes from an existing [`MoldPack`].
    pub fn add_pack(&mut self, pack: &MoldPack) -> &mut Self {
        for asset in &pack.assets {
            self.upsert_asset(asset.clone());
        }
        for scene in &pack.scenes {
            self.scenes.push(scene.clone());
        }
        self
    }

    /// Materialize the in-memory [`MoldPack`].
    pub fn build(&self) -> MoldPack {
        MoldPack {
            assets: self.assets.clone(),
            scenes: self.scenes.clone(),
        }
    }

    /// Encode this pack into a deterministic `MOLDPAK1` little-endian binary buffer
    /// with the streaming byte-offset directory (`MOLDPAK_FLAG_INDEXED`).
    pub fn to_bytes(&self) -> Result<Vec<u8>> {
        Ok(self.build().to_bytes()?)
    }

    /// Explicit alias for [`MoldPackBuilder::to_bytes`], encoding this pack with the streaming
    /// indexed directory (`MOLDPAK_FLAG_INDEXED`, plus `MOLDPAK_FLAG_EXTENDED_SKIN` when any
    /// skinned asset carries ragdoll capsules or attachment sockets).
    pub fn to_bytes_indexed(&self) -> Result<Vec<u8>> {
        self.to_bytes()
    }

    /// Encode and write this pack to `path`, returning the number of bytes written.
    pub fn write_file(&self, path: impl AsRef<Path>) -> Result<usize> {
        let bytes = self.to_bytes()?;
        std::fs::write(path.as_ref(), &bytes)?;
        Ok(bytes.len())
    }
}

/// Read, verify the FNV-1a64 payload checksum, and decode a `.moldpack` file from disk.
pub fn read_moldpack(path: impl AsRef<Path>) -> Result<MoldPack> {
    let bytes = std::fs::read(path.as_ref())?;
    Ok(MoldPack::from_bytes(&bytes)?)
}

/// Read and validate only the 32-byte `MOLDPAK1` header of a `.moldpack` file on disk without
/// decoding the asset or scene payload.
pub fn inspect_moldpack(path: impl AsRef<Path>) -> Result<MoldPackHeader> {
    let mut file = File::open(path.as_ref())?;
    let mut header_buf = [0u8; MOLDPAK_HEADER_BYTES];
    let mut filled = 0usize;
    while filled < MOLDPAK_HEADER_BYTES {
        let n = file.read(&mut header_buf[filled..])?;
        if n == 0 {
            break;
        }
        filled += n;
    }
    Ok(MoldPack::inspect_header(&header_buf[..filled])?)
}

/// Read and decode only the `MOLDPAK1` header and streaming byte-offset directory table of a
/// `.moldpack` file on disk without decoding any mesh buffers or PNG textures.
pub fn inspect_moldpack_index(path: impl AsRef<Path>) -> Result<MoldPackIndex> {
    let bytes = std::fs::read(path.as_ref())?;
    Ok(MoldPack::inspect_index(&bytes)?)
}

/// Lazily load a single named [`PackAsset`] from an indexed `.moldpack` file on disk using its
/// streaming directory offset without decoding other assets or scenes.
pub fn load_moldpack_asset(path: impl AsRef<Path>, name: &str) -> Result<PackAsset> {
    let bytes = std::fs::read(path.as_ref())?;
    Ok(MoldPack::load_asset_by_name(&bytes, name)?)
}

/// Lazily load a single named [`PackScene`] from an indexed `.moldpack` file on disk using its
/// streaming directory offset without decoding asset geometry or PNG textures.
pub fn load_moldpack_scene(path: impl AsRef<Path>, name: &str) -> Result<PackScene> {
    let bytes = std::fs::read(path.as_ref())?;
    Ok(MoldPack::load_scene_by_name(&bytes, name)?)
}
