#![forbid(unsafe_code)]
//! Declarative MMO zone/biome compiler and modular trim-sheet UV pipeline.
//!
//! Extracted from `mesh-model` so world/biome compilation compiles in parallel with core
//! geometry and character crates while remaining `#![forbid(unsafe_code)]` and
//! `wasm32`-compatible.

pub mod foliage_scatter;
pub mod terrain;
pub mod trim_sheet;
pub mod zone_compiler;

pub use foliage_scatter::{
    FoliageBiomeLayer, FoliageExclusionZone, FoliageScatterReport, FoliageScatterSpec,
    ScatteredFoliageInstance, point_in_exclusion_zone, scatter_foliage_instances,
};
pub use terrain::{
    CompiledTerrainField, RoadSplineKind, RoadSplineSpec, TerrainChunk, TerrainCompileOutput,
    TerrainMetrics, TerrainSpec, compile_terrain, encode_rgba8_png,
};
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
