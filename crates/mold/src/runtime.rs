//! Zero-allocation runtime character animation controller for **Kiln** and **Primitive**.
//!
//! Streams a single skinned asset directly out of an indexed `MOLDPAK1` binary buffer or file
//! without decoding other assets or scenes in the pack, then evaluates smooth C¹ cosine
//! crossfades, analytic two-bone IK, bone/socket world matrices, and synchronized ragdoll
//! world capsules in-place with zero per-frame heap allocations.

use crate::error::{MoldError, Result};
use crate::pack::MoldPack;
use std::path::Path;

pub use mesh_model::character_skin::TwoBoneIkResult;
pub use mesh_model::character_skin::runtime::{
    CharacterAnimator, CrossfadeState, PlaybackState, WorldCapsule,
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
