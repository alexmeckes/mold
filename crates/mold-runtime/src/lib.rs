#![forbid(unsafe_code)]
//! Lightweight, `#![forbid(unsafe_code)]` runtime loader, lazy world streamer, and
//! zero-allocation skeletal character animator for `MOLDPAK1` binary asset packs.
//!
//! Depends ONLY on `serde`, `thiserror`, and `std` (plus optional `schemars` when enabled by
//! authoring tools)—no `mesh-model`, no exact-arithmetic `num-bigint`, and no `wgpu`.

pub mod animator;
pub mod error;
pub mod ik;
pub mod moldpack;
pub mod types;
pub mod world_streamer;

pub use animator::{
    CharacterAnimator, CrossfadeState, PlaybackState, SpringChainConfig, WorldCapsule,
    animator_from_moldpack_asset, animator_from_moldpack_file, bake_spring_chain_to_clip_for_bones,
};
pub use error::{Result, RuntimeError};
pub use ik::{TwoBoneIkResult, solve_two_bone_ik};
pub use moldpack::{
    MOLDPAK_FLAG_EXTENDED_SKIN, MOLDPAK_FLAG_INDEXED, MOLDPAK_HEADER_BYTES, MOLDPAK_MAGIC,
    MOLDPAK_VERSION, MoldPack, MoldPackHeader, MoldPackIndex, PackAsset, PackBone, PackCollider,
    PackEntryRef, PackMesh, PackMorphTarget, PackRagdollCapsule, PackScene, PackSceneInstance,
    PackSkin, PackSocket, PackSubMesh, PackTexture, inspect_moldpack, inspect_moldpack_index,
    load_moldpack_asset, load_moldpack_scene, read_moldpack,
};
pub use types::{
    AlphaMode, BoneCapsule, Clip, Frame, JointLimit, MAX_BONES, Material, PackClip, PackMaterial,
    Pose, PoseKey, TextureReference,
};
pub use world_streamer::{
    StreamedInstance, StreamingDelta, TerrainSample, WorldStreamer, WorldStreamerConfig,
    world_streamer_from_moldpack_file,
};
