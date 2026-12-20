//! Zero-allocation runtime character animation & lazy world-streaming controllers for **Kiln**
//! and **Primitive**.
//!
//! - [`CharacterAnimator`]: streams a single skinned asset directly out of an indexed `MOLDPAK1`
//!   binary buffer or file without decoding other assets or scenes in the pack, then evaluates
//!   smooth C¹ cosine crossfades, 2D locomotion blendspaces ([`BlendSpace2DSample`]), masked
//!   upper-body overlay clips, analytic two-bone IK, head & eye look-at ([`LookAtConfig`],
//!   [`LookAtResult`]), zero-allocation secondary-motion spring bone chains
//!   ([`SpringChainConfig`]), bone/socket world matrices, and synchronized ragdoll world capsules
//!   in-place with zero per-frame heap allocations.
//! - [`retarget_clip`]: cross-proportion and cross-tier skeletal animation clip retargeting
//!   ([`RetargetOptions`], [`RetargetReport`]).
//! - [`WorldStreamer`]: opens an indexed `MOLDPAK1` directory without loading heavy meshes or
//!   textures, streams/evicts scene assets by camera distance with hysteresis, selects LODs by
//!   distance, and answers `< 1 µs` 2D uniform-grid terrain height/normal queries
//!   ([`TerrainSample`]).

use crate::error::{MoldError, Result};
use crate::pack::MoldPack;
use std::path::Path;

pub use mesh_model::character_skin::TwoBoneIkResult;
pub use mesh_model::character_skin::retarget::{RetargetOptions, RetargetReport, retarget_clip};
pub use mesh_model::character_skin::runtime::{
    BlendSpace2DSample, CharacterAnimator, CrossfadeState, LookAtConfig, LookAtResult,
    PlaybackState, SpringChainConfig, WorldCapsule, bake_spring_chain_to_clip,
};
pub use mesh_model::world_streamer::{
    StreamedInstance, StreamingDelta, TerrainSample, WorldStreamer,
};

/// Lazily stream ONLY `asset_name` from an indexed `MOLDPAK1` byte slice (without decoding any
/// other assets or scenes in the pack) and construct a ready-to-tick [`CharacterAnimator`] from
/// its [`crate::PackSkin`].
pub fn animator_from_moldpack_asset(bytes: &[u8], asset_name: &str) -> Result<CharacterAnimator> {
    let asset = MoldPack::load_asset_by_name(bytes, asset_name)?;
    let skin = asset.skin.ok_or_else(|| {
        MoldError::InvalidArgument(format!(
            "MOLDPAK1 asset '{asset_name}' does not contain skeletal skin data"
        ))
    })?;
    Ok(CharacterAnimator::from_pack_skin(skin)?)
}

/// Read an indexed `.moldpack` file from disk, lazily decode ONLY `asset_name`, and construct a
/// ready-to-tick [`CharacterAnimator`] from its [`crate::PackSkin`].
pub fn animator_from_moldpack_file(
    path: impl AsRef<Path>,
    asset_name: &str,
) -> Result<CharacterAnimator> {
    let bytes = std::fs::read(path.as_ref())?;
    animator_from_moldpack_asset(&bytes, asset_name)
}

/// Read an indexed `.moldpack` file from disk and construct a lazy [`WorldStreamer`] that
/// inspects only the pack directory and scene placements until assets enter the camera radius.
pub fn world_streamer_from_moldpack_file(path: impl AsRef<Path>) -> Result<WorldStreamer> {
    let bytes = std::fs::read(path.as_ref())?;
    Ok(WorldStreamer::from_moldpack_bytes(bytes)?)
}
