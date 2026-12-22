//! Zero-allocation runtime character animation & lazy world-streaming controllers for **Kiln**
//! and **Primitive**.
//!
//! Backed by the lightweight standalone [`mold_runtime`] crate so downstream engines can embed
//! only `mold-runtime` without pulling in the authoring kernel:
//! - [`CharacterAnimator`]: streams a single skinned asset directly out of an indexed `MOLDPAK1`
//!   binary buffer or file, then evaluates smooth C¹ cosine crossfades, 2D locomotion blendspaces
//!   ([`BlendSpace2DSample`]), masked upper-body overlay clips, analytic two-bone IK, head & eye
//!   look-at ([`LookAtConfig`], [`LookAtResult`]), secondary spring-bone chains
//!   ([`SpringChainConfig`]), bone/socket world matrices, and ragdoll world capsules with zero
//!   per-frame heap allocations.
//! - [`retarget_clip`]: cross-proportion and cross-tier skeletal animation clip retargeting
//!   ([`RetargetOptions`], [`RetargetReport`]).
//! - [`WorldStreamer`], [`TrimeshBvh`], and [`NavMesh`]: lazy `.moldpack` streaming, frustum
//!   culling, `< 1 µs` terrain height queries, static world physics queries, and pathfinding.

use crate::error::Result;
use std::path::Path;

pub use mesh_model::character_skin::retarget::{RetargetOptions, RetargetReport, retarget_clip};
pub use mesh_model::character_skin::runtime::bake_spring_chain_to_clip;
pub use mold_runtime::{
    BlendSpace2DSample, BvhNode, CapsuleSweepHit, CharacterAnimator, CrossfadeState, Frustum,
    InstanceBatch, LookAtConfig, LookAtResult, NavMesh, NavPathScratch, NavPoly, NavPortal,
    OffMeshLink, PlaybackState, RayHit, SphereCastHit, SpringChainConfig, StreamedInstance,
    StreamingDelta, TerrainSample, TerrainSampleRef, TrimeshBvh, TwoBoneIkResult, WorldCapsule,
    WorldStreamer, WorldStreamerConfig, stitch_navmesh_chunks,
};

/// Lazily stream ONLY `asset_name` from an indexed `MOLDPAK1` byte slice (without decoding any
/// other assets or scenes in the pack) and construct a ready-to-tick [`CharacterAnimator`] from
/// its [`crate::PackSkin`].
pub fn animator_from_moldpack_asset(bytes: &[u8], asset_name: &str) -> Result<CharacterAnimator> {
    Ok(mold_runtime::animator_from_moldpack_asset(
        bytes, asset_name,
    )?)
}

/// Read an indexed `.moldpack` file from disk, lazily decode ONLY `asset_name`, and construct a
/// ready-to-tick [`CharacterAnimator`] from its [`crate::PackSkin`].
pub fn animator_from_moldpack_file(
    path: impl AsRef<Path>,
    asset_name: &str,
) -> Result<CharacterAnimator> {
    Ok(mold_runtime::animator_from_moldpack_file(path, asset_name)?)
}

/// Read an indexed `.moldpack` file from disk and construct a lazy [`WorldStreamer`] that
/// inspects only the pack directory and scene placements until assets enter the camera radius.
pub fn world_streamer_from_moldpack_file(path: impl AsRef<Path>) -> Result<WorldStreamer> {
    Ok(mold_runtime::world_streamer_from_moldpack_file(path)?)
}
