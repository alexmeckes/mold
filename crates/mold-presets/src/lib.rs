#![forbid(unsafe_code)]
//! Game-specific character archetype and multi-zone PBR paint presets for **Mold**.
//!
//! Keeps domain-specific character silhouettes (`Heroic`, `Stylized`, `Athletic`, `Stout`,
//! `Quadruped`) and outfit/coat paint presets (`FrontierRanger`, `ArmoredKnight`,
//! `StylizedHero`, `TimberWolf`) cleanly separated from the general-purpose SDF sculpting and
//! procedural PBR baking mechanisms in `mesh-model`.

pub mod character_base;
pub mod character_paint;
pub mod sdf;

pub use character_base::{
    BipedLandmarks, BipedProfile, CharacterArchetype, CharacterBaseOptions, CharacterPose,
    QuadrupedLandmarks, athletic_options, biped_profile, build_biped_nodes, build_quadruped_nodes,
    heroic_options, quadruped_options, stout_options, stylized_options,
};
pub use character_paint::{
    BeltPaintSpec, CharacterPaintPreset, CharacterZoneMaterial, FacialPaintSpec,
    PresetFacialDefaults, PresetZoneLayer, PresetZoneTarget, preset_belt_defaults,
    preset_facial_defaults, preset_zone_layers,
};
pub use sdf::{SdfBoolOp, SdfNode, SdfPrimitiveKind};
