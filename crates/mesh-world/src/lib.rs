#![forbid(unsafe_code)]
//! Declarative MMO zone/biome compiler and modular trim-sheet UV pipeline.
//!
//! Extracted from `mesh-model` so world/biome compilation compiles in parallel with core
//! geometry and character crates while remaining `#![forbid(unsafe_code)]` and
//! `wasm32`-compatible.

pub mod trim_sheet;
pub mod zone_compiler;

pub use trim_sheet::{
    TrimBand, TrimSheetReport, TrimSheetSpec, auto_assign_architectural_bands, unwrap_to_trim_sheet,
};
pub use zone_compiler::{
    CompiledZone, ResolvedStructureTransform, ScatterPropKind, SocketSnapSpec,
    TerrainFoundationSpec, TerrainOpeningSpec, TerrainRoadSpec, TerrainTerraceSpec,
    ZoneCompileReport, ZoneManifest, ZoneModularKitSpec, ZoneOffMeshLinkSpec, ZonePoiCheck,
    ZonePoiSpec, ZoneScatterSpec, ZoneSightlineCheck, ZoneSightlineSpec, ZoneStructurePlacement,
    ZoneTerrainSpec, ZoneValidationReport, ZoneValidationSpec, compile_zone, validate_zone_spatial,
};
