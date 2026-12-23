#![forbid(unsafe_code)]
//! Pure-safe-Rust GPU block texture compression (BC1 / BC4 / BC5 / BC7 / ETC2), mipmap chain
//! generation, KTX2 binary container writer/verifier, and CPU decoders.
//!
//! Zero external geometry dependencies, deterministic, `#![forbid(unsafe_code)]`, and
//! `wasm32`-compatible.

pub mod bc7;
pub mod etc2;
pub mod texture_compress;

#[derive(Debug, thiserror::Error)]
pub enum TextureError {
    #[error("invalid texture operation: {0}")]
    Invalid(String),
}

pub(crate) fn invalid(s: impl Into<String>) -> TextureError {
    TextureError::Invalid(s.into())
}

pub use bc7::{
    bc7_block_mode, decode_bc7_block, decode_bc7_image_rgba, encode_bc7_block,
    encode_bc7_image_rgb, encode_bc7_image_rgba,
};
pub use etc2::{
    Etc2Mode, decode_etc2_block, decode_etc2_image_rgb, decode_etc2_image_rgba, encode_etc2_block,
    encode_etc2_h_mode, encode_etc2_image_rgb, encode_etc2_image_rgba, encode_etc2_indiv_or_diff,
    encode_etc2_planar, encode_etc2_t_mode, etc2_block_mode,
};
pub use texture_compress::{
    BcnFormat, KTX2_IDENTIFIER, Ktx2LevelInfo, Ktx2Summary, MipLevel, TextureBlockFormat,
    VK_FORMAT_BC1_RGB_SRGB_BLOCK, VK_FORMAT_BC1_RGB_UNORM_BLOCK, VK_FORMAT_BC4_UNORM_BLOCK,
    VK_FORMAT_BC5_UNORM_BLOCK, VK_FORMAT_BC7_SRGB_BLOCK, VK_FORMAT_BC7_UNORM_BLOCK,
    VK_FORMAT_ETC2_R8G8B8_SRGB_BLOCK, VK_FORMAT_ETC2_R8G8B8_UNORM_BLOCK, compute_psnr_u8,
    compute_rmse_u8, decode_bc1_block, decode_bc1_image, decode_bc4_block, decode_bc4_image,
    decode_bc5_image, encode_bc1_block, encode_bc1_image, encode_bc1_image_rgba, encode_bc4_block,
    encode_bc4_image, encode_bc5_image, extract_ktx2_level, generate_mipmaps_gray,
    generate_mipmaps_rg, generate_mipmaps_rgb, generate_mipmaps_rgba, inspect_ktx2,
    mip_level_count, rgb_to_rg, write_ktx2_bc1, write_ktx2_bc4, write_ktx2_bc5, write_ktx2_bc7,
    write_ktx2_etc2,
};
