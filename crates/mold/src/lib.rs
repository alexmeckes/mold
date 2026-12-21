#![forbid(unsafe_code)]
//! Ergonomic Rust library facade for **Mold** — a deterministic, watertight CAD & game-asset
//! polygon modeling engine.
//!
//! Embed `mold` directly in a Rust game engine (such as **Kiln**) or procedural asset tool with
//! zero JSON boilerplate and zero FFI to obtain:
//! 1. **Direct zero-parse GPU-ready buffers** ([`EngineAsset`], [`EngineMesh`], [`SubMesh`],
//!    [`ColliderMesh`]) containing indexed `positions`, `normals`, `uvs`, `tangents`, `indices`,
//!    submesh material slices, `LOD0..LODn`, and convex collision proxies ready to upload into
//!    `wgpu`.
//! 2. **Full export & checkpoint support** (`.to_glb_bytes()`, `.write_glb(path)`,
//!    `.to_obj_string()`, `.to_binary_checkpoint()`, [`Model::from_binary`]).
//!
//! # Quick Start (Kiln Game-Asset Pipeline)
//!
//! ```no_run
//! use mold::prelude::*;
//!
//! # fn main() -> mold::Result<()> {
//! let recess = Model::box_solid([1.2, 0.8, 0.4])?.translate([0.0, 0.0, 1.25])?;
//!
//! let asset = Model::sketch_extrude(
//!         ProfileShape::RoundedRectangle {
//!             center: [0.0, 0.0],
//!             size: [2.0, 1.6],
//!             radius: 0.2,
//!             segments: 4,
//!         },
//!         vec![],
//!         1.2,
//!     )?
//!     .chamfer_outer_caps(0.1)?
//!     .boolean_diff(&recess)?
//!     .assign_material_all(
//!         "hull_armor",
//!         PbrMaterial::new("hull_armor", [0.22, 0.26, 0.30, 1.0])
//!             .metallic(0.85)
//!             .roughness(0.35),
//!     )?
//!     .assign_material_by_normal(
//!         "emissive_trim",
//!         [1.0, 0.0, 0.0],
//!         0.99,
//!         PbrMaterial::new("emissive_trim", [0.1, 0.85, 1.0, 1.0])
//!             .roughness(0.2)
//!             .emissive([0.1, 0.7, 1.0]),
//!     )?
//!     .smart_uv_unwrap(SmartUvOptions::default())?
//!     .generate_lods(&[0.5, 0.25], LodMethod::Qem)?
//!     .fit_collision(AutoCollisionMode::ConvexHull, 1, 32, "kiln_crate")?
//!     .to_engine_asset("kiln_crate")?;
//!
//! // Upload `asset.lod0.positions`, `normals`, `uvs`, `tangents`, `indices` straight to `wgpu`,
//! // or export a complete multi-LOD + collider GLB bundle:
//! let _glb_bytes = asset.to_glb_bytes()?;
//! # Ok(())
//! # }
//! ```

mod assembly;
pub mod builder;
pub mod engine;
pub mod error;
pub mod pack;
mod rig;
pub mod runtime;
mod scene;

pub use assembly::Assembly;
pub use builder::Model;
pub use engine::{ColliderMesh, EngineAsset, EngineMesh, PbrMaterial, SubMesh};
pub use error::{MoldError, Result};
pub use mold_presets as presets;
pub use mold_runtime::{self, ClearcoatSpec, UvTransform};
pub use pack::{
    FilePackSource, MOLDPAK_FLAG_EXTENDED_SKIN, MOLDPAK_FLAG_INDEXED, MOLDPAK_HEADER_BYTES,
    MOLDPAK_MAGIC, MOLDPAK_VERSION, MemoryPackSource, MoldPack, MoldPackBuilder, MoldPackHeader,
    MoldPackIndex, PackAsset, PackBone, PackCollider, PackEntryRef, PackMesh, PackMorphTarget,
    PackRagdollCapsule, PackScene, PackSceneInstance, PackSkin, PackSocket, PackSource,
    PackSubMesh, PackTexture, inspect_moldpack, inspect_moldpack_index, load_moldpack_asset,
    load_moldpack_scene, read_moldpack,
};
pub use rig::{EngineBone, EngineMorphTarget, SkinnedEngineAsset};
pub use runtime::{
    CharacterAnimator, CrossfadeState, PlaybackState, SpringChainConfig, StreamedInstance,
    StreamingDelta, TerrainSample, TerrainSampleRef, WorldCapsule, WorldStreamer,
    WorldStreamerConfig, animator_from_moldpack_asset, animator_from_moldpack_file,
    bake_spring_chain_to_clip, world_streamer_from_moldpack_file,
};
pub use scene::{EngineInstance, EngineScene, Scene};

// Key re-exported geometry kernel types so callers rarely need to import `mesh_model` directly.
pub use mesh_document::{Command, Document};
pub use mesh_model::{
    BooleanKind, EdgeId, FaceId, Operation, PolyMesh, ProfileHole as NamedHole, ProfileShape,
    VertexId,
    assembly_clearance::{
        self, Classification as ClearanceClassification, PairReport as ClearancePairReport,
        Report as ClearanceReport,
    },
    boolean::CutSide,
    branch_graph::{
        self, BranchGraphEdge, BranchGraphNode, BranchGraphNodeKind, BranchGraphParams,
        BranchGraphStation,
    },
    branch_network::{self, BranchNetworkArm, BranchNetworkParams, BranchNetworkStation},
    building_roof::{self, BuildingRoofParams, RoofFootprint, RoofStyle},
    character_skin::{
        AnimationPreset, AutoRigReport, AutoSkinOptions, Bone, BoneCapsule, BoneSummary,
        CharacterAuditOptions, CharacterAuditReport, Clip, JointLimit, MirrorWeightsOptions,
        MirrorWeightsReport, MorphDelta, MorphPreset, MorphTarget, Pose, PoseReport,
        PoseStressSample, RagdollOptions, RagdollSpec, RigPreset, RootMotionDelta,
        RootMotionResult, TwoBoneIkResult, WeightTransferMode, WeightTransferOptions,
        WeightTransferReport, attach_rigid_to_bone, attach_rigid_to_bone_by_name, audit_character,
        blend_clips_to_clip, blend_poses, blend_poses_masked, evaluate_clip_pose,
        evaluate_skinned_mesh_for_preview, extract_root_motion, fit_ragdoll_capsules,
        frame_from_translation_euler_deg, mirror_morph_target, mirror_skin_weights,
        pair_symmetric_bone, preset_bones, procedural_morph_target_for_skin,
        skin_matrices_for_pose, solve_two_bone_ik, transfer_skin_weights,
    },
    collision::{AutoCollisionMode, VhacdOptions},
    deform::Deformation,
    frond::{self, FrondParams, LeafletArrangement},
    game::{
        BakeOptions, BakedMaps, BeltPaintSpec, CableStyle, CatenaryCableOptions,
        CharacterArchetype, CharacterBaseOptions, CharacterBaseResult, CharacterPaintPreset,
        CharacterPaintResult, CharacterPaintSpec, CharacterPartInput, CharacterPose,
        CharacterSocket, CharacterZoneMaterial, CharacterZoneRule, CharacterZoneTarget,
        ComposeCharacterOptions, ComposedCharacterResult, FacialPaintSpec, FoliageCardAsset,
        FoliageCardKind, FoliageCardOptions, GarmentShellOptions, GarmentShellResult, HairAsset,
        HairGeometryMode, HairOptions, HairStyle, HighToLowBakeOptions, MirrorAxis,
        MirrorWeldOptions, MirrorWeldReport, QuadRetopoOptions, QuadRetopoResult, SculptBrushKind,
        SculptFalloff, SculptNoiseKind, SculptSymmetry, SdfBlendOptions, SdfBlendResult, SdfBoolOp,
        SdfNode, SdfPrimitiveKind, SmartUvOptions, SmartUvReport, VoxelRemeshOptions,
        VoxelRemeshResult,
        assembly_export::{AssemblyAtlasOptions, AssemblyAtlasReport, bake_assembly_atlas},
        build_catenary_cable, build_character_base, build_character_hair, build_foliage_cards,
        build_sdf_blend_mesh, compose_skinned_character,
        derived::LodMethod,
        export::{AlphaMode, EmbeddedTextures, Material, TextureReference},
        extract_garment_shell, mirror_weld_mesh, quad_retopo_mesh,
        synth::{
            DecalKind, DecalSpec, MaterialPreset, MaterialSynthOptions, SynthesizedMaterialMaps,
            TopCoatKind,
        },
        synthesize_character_pbr,
        uv::lscm::{LscmUnwrapOptions, LscmUnwrapReport},
        world_kit::{
            ModularKitOptions, ModularKitOutput, ModularPiece, ModularPieceKind, TerrainTile,
            TiledTerrainOptions, TiledTerrainOutput, build_modular_kit, build_tiled_terrain,
        },
    },
    general_bevel::GeneralBevelResult,
    import::{ImportOptions, ImportReport, RepairOptions, RepairReport, RepairStats},
    leaf_blade::{self, LeafBladeParams, LeafStation, LeafTip},
    plant_rosette::{self, PlantRosetteParams, RosetteBlade},
    remesh::{
        IsotropicRemeshOptions, IsotropicRemeshReport, IsotropicRemeshStats, isotropic_remesh,
    },
    root_flare::{self, RootFlareLobe, RootFlareParams},
    scene::{
        ExclusionZone, ScatterOptions, SceneAsset, SceneGlbOptions, SceneGlbSummary, SceneGraph,
        SceneInstance,
    },
    stair_flights::{self, StairFlightsParams, StairTurn},
    stairs::{self, StairsParams},
    stl::StlSummary,
    terrain_corridor::{self, TerrainCorridorParams},
    terrain_footprint::{self, TerrainFootprintParams},
    terrain_grade::{self, TerrainGradeParams},
    terrain_network::{
        self, TerrainNetworkJunction, TerrainNetworkNode, TerrainNetworkParams, TerrainRoundedTurn,
        TerrainSectionKnot,
    },
    terrain_strip::{self, TerrainStripParams},
    threemf::{ThreeMfSummary, ThreeMfUnit},
    vcolor::{
        CarveKind, CarvePathOptions, CarvePathReport, CarvePathStats, VertexColorMode,
        VertexColorOptions, VertexColorReport, VertexColorStats, bake_vertex_colors,
        carve_heightfield_path,
    },
    wall_path::{self, WallOpening, WallOpeningPosition, WallPathParams},
};

/// Convenient glob import for everyday Mold modeling and engine asset pipelines.
pub mod prelude {
    pub use crate::{
        AlphaMode, AnimationPreset, Assembly, AssemblyAtlasOptions, AssemblyAtlasReport,
        AutoCollisionMode, AutoRigReport, AutoSkinOptions, BakeOptions, BakedMaps, BeltPaintSpec,
        Bone, BoneCapsule, BoneSummary, BooleanKind, BranchGraphEdge, BranchGraphNode,
        BranchGraphNodeKind, BranchGraphParams, BranchGraphStation, BranchNetworkArm,
        BranchNetworkParams, BranchNetworkStation, BuildingRoofParams, CableStyle, CarveKind,
        CarvePathOptions, CarvePathReport, CarvePathStats, CatenaryCableOptions, CharacterAnimator,
        CharacterArchetype, CharacterAuditOptions, CharacterAuditReport, CharacterBaseOptions,
        CharacterBaseResult, CharacterPaintPreset, CharacterPaintResult, CharacterPaintSpec,
        CharacterPartInput, CharacterPose, CharacterSocket, CharacterZoneMaterial,
        CharacterZoneRule, CharacterZoneTarget, ClearanceClassification, ClearancePairReport,
        ClearanceReport, ClearcoatSpec, Clip, ColliderMesh, ComposeCharacterOptions,
        ComposedCharacterResult, CrossfadeState, CutSide, DecalKind, DecalSpec, Deformation,
        EdgeId, EmbeddedTextures, EngineAsset, EngineBone, EngineInstance, EngineMesh,
        EngineMorphTarget, EngineScene, ExclusionZone, FaceId, FacialPaintSpec, FilePackSource,
        FoliageCardAsset, FoliageCardKind, FoliageCardOptions, FrondParams, GarmentShellOptions,
        GarmentShellResult, GeneralBevelResult, HairAsset, HairGeometryMode, HairOptions,
        HairStyle, HighToLowBakeOptions, ImportOptions, ImportReport, IsotropicRemeshOptions,
        IsotropicRemeshReport, IsotropicRemeshStats, JointLimit, LeafBladeParams, LeafStation,
        LeafTip, LeafletArrangement, LodMethod, LscmUnwrapOptions, LscmUnwrapReport,
        MOLDPAK_FLAG_EXTENDED_SKIN, MOLDPAK_FLAG_INDEXED, MOLDPAK_HEADER_BYTES, MOLDPAK_MAGIC,
        MOLDPAK_VERSION, Material, MaterialPreset, MaterialSynthOptions, MemoryPackSource,
        MirrorAxis, MirrorWeightsOptions, MirrorWeightsReport, MirrorWeldOptions, MirrorWeldReport,
        Model, ModularKitOptions, ModularKitOutput, ModularPiece, ModularPieceKind, MoldError,
        MoldPack, MoldPackBuilder, MoldPackHeader, MoldPackIndex, MorphDelta, MorphPreset,
        MorphTarget, NamedHole, PackAsset, PackBone, PackCollider, PackEntryRef, PackMesh,
        PackMorphTarget, PackRagdollCapsule, PackScene, PackSceneInstance, PackSkin, PackSocket,
        PackSource, PackSubMesh, PackTexture, PbrMaterial, PlantRosetteParams, PlaybackState,
        PolyMesh, Pose, PoseReport, PoseStressSample, ProfileShape, QuadRetopoOptions,
        QuadRetopoResult, RagdollOptions, RagdollSpec, RepairOptions, RepairReport, RepairStats,
        Result, RigPreset, RoofFootprint, RoofStyle, RootFlareLobe, RootFlareParams,
        RootMotionDelta, RootMotionResult, RosetteBlade, ScatterOptions, Scene, SceneAsset,
        SceneGlbOptions, SceneGlbSummary, SceneGraph, SceneInstance, SculptBrushKind,
        SculptFalloff, SculptNoiseKind, SculptSymmetry, SdfBlendOptions, SdfBlendResult, SdfBoolOp,
        SdfNode, SdfPrimitiveKind, SkinnedEngineAsset, SmartUvOptions, SmartUvReport,
        SpringChainConfig, StairFlightsParams, StairTurn, StairsParams, StlSummary,
        StreamedInstance, StreamingDelta, SubMesh, SynthesizedMaterialMaps, TerrainCorridorParams,
        TerrainFootprintParams, TerrainGradeParams, TerrainNetworkJunction, TerrainNetworkNode,
        TerrainNetworkParams, TerrainRoundedTurn, TerrainSample, TerrainSampleRef,
        TerrainSectionKnot, TerrainStripParams, TerrainTile, TextureReference, ThreeMfSummary,
        ThreeMfUnit, TiledTerrainOptions, TiledTerrainOutput, TopCoatKind, TwoBoneIkResult,
        UvTransform, VertexColorMode, VertexColorOptions, VertexColorReport, VertexColorStats,
        VertexId, VhacdOptions, VoxelRemeshOptions, VoxelRemeshResult, WallOpening,
        WallOpeningPosition, WallPathParams, WeightTransferMode, WeightTransferOptions,
        WeightTransferReport, WorldCapsule, WorldStreamer, WorldStreamerConfig,
        animator_from_moldpack_asset, animator_from_moldpack_file, attach_rigid_to_bone,
        attach_rigid_to_bone_by_name, audit_character, bake_assembly_atlas,
        bake_spring_chain_to_clip, bake_vertex_colors, blend_clips_to_clip, blend_poses,
        blend_poses_masked, build_catenary_cable, build_character_base, build_character_hair,
        build_foliage_cards, build_modular_kit, build_sdf_blend_mesh, build_tiled_terrain,
        carve_heightfield_path, compose_skinned_character, evaluate_clip_pose,
        evaluate_skinned_mesh_for_preview, extract_garment_shell, extract_root_motion,
        fit_ragdoll_capsules, frame_from_translation_euler_deg, inspect_moldpack,
        inspect_moldpack_index, isotropic_remesh, load_moldpack_asset, load_moldpack_scene,
        mirror_morph_target, mirror_skin_weights, mirror_weld_mesh, pair_symmetric_bone,
        preset_bones, procedural_morph_target_for_skin, quad_retopo_mesh, read_moldpack,
        skin_matrices_for_pose, solve_two_bone_ik, synthesize_character_pbr, transfer_skin_weights,
        world_streamer_from_moldpack_file,
    };
}
