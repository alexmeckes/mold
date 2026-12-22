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
    FilePackSource, MOLDPAK_FLAG_EXTENDED_MATERIALS, MOLDPAK_FLAG_EXTENDED_SKIN,
    MOLDPAK_FLAG_INDEXED, MOLDPAK_FLAG_WORLD_PHYSICS_NAV, MOLDPAK_HEADER_BYTES, MOLDPAK_MAGIC,
    MOLDPAK_VERSION, MemoryPackSource, MoldPack, MoldPackBuilder, MoldPackHeader, MoldPackIndex,
    PackAsset, PackBone, PackCollider, PackEntryRef, PackMesh, PackMorphTarget, PackRagdollCapsule,
    PackScene, PackSceneInstance, PackSkin, PackSocket, PackSource, PackSubMesh, PackTexture,
    WorldPhysicsNav, inspect_moldpack, inspect_moldpack_index, load_moldpack_asset,
    load_moldpack_scene, read_moldpack,
};
pub use rig::{EngineBone, EngineMorphTarget, SkinnedEngineAsset};
pub use runtime::{
    BlendSpace2DSample, BvhNode, CapsuleSweepHit, CharacterAnimator, CrossfadeState, Frustum,
    InstanceBatch, LookAtConfig, LookAtResult, NavMesh, NavPathScratch, NavPoly, NavPortal,
    OffMeshLink, PlaybackState, RayHit, RetargetOptions, RetargetReport, SphereCastHit,
    SpringChainConfig, StreamedInstance, StreamingDelta, TerrainSample, TerrainSampleRef,
    TrimeshBvh, WorldCapsule, WorldStreamer, WorldStreamerConfig, animator_from_moldpack_asset,
    animator_from_moldpack_file, bake_spring_chain_to_clip, stitch_navmesh_chunks,
    world_streamer_from_moldpack_file,
};
pub use scene::{EngineInstance, EngineScene, Scene};

// Key re-exported geometry kernel types so callers rarely need to import `mesh_model` directly.
pub use mesh_document::{
    Command, Document, MateConstraint, SceneGraph as DocumentSceneGraph, SceneNode,
    program::ScalarExpr, scene_graph,
};
pub use mesh_model::{
    BooleanKind, EdgeId, FaceId, Operation, PolyMesh, ProfileHole as NamedHole, ProfileShape,
    VertexId,
    assembly_clearance::{
        self, Classification as ClearanceClassification, PairReport as ClearancePairReport,
        Report as ClearanceReport,
    },
    bishop_frame::{
        BishopFrame, BishopSweepOptions, bridge_unmatched_loops, compute_bishop_frames,
        sweep_bishop_3d,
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
        CharacterAuditOptions, CharacterAuditReport, CharacterSkin, Clip, FabrikResult,
        InterpolationMode, JointLimit, MirrorWeightsOptions, MirrorWeightsReport, MorphDelta,
        MorphPreset, MorphTarget, Pose, PoseReport, PoseStressSample, RagdollOptions, RagdollSpec,
        RigPreset, RootMotionDelta, RootMotionResult, TwoBoneIkResult, VoxelHeatBindOptions,
        WeightTransferMode, WeightTransferOptions, WeightTransferReport, attach_rigid_to_bone,
        attach_rigid_to_bone_by_name, audit_character, auto_bind_voxel_heat, blend_clips_to_clip,
        blend_poses, blend_poses_additive, blend_poses_masked, deform_mesh_dqs, evaluate_clip_pose,
        evaluate_skinned_mesh_for_preview, extract_root_motion, fit_ragdoll_capsules,
        frame_from_translation_euler_deg, mirror_morph_target, mirror_skin_weights,
        pair_symmetric_bone, preset_bones, procedural_morph_target_for_skin, retarget_clip,
        sample_pose_cubic, skin_matrices_for_pose, solve_fabrik_ik, solve_two_bone_ik,
        transfer_skin_weights,
    },
    collision::{AutoCollisionMode, VhacdOptions},
    deform::Deformation,
    frond::{self, FrondParams, LeafletArrangement},
    game::{
        BakeOptions, BakedMaps, BeltPaintSpec, BlendMode, CableStyle, CatenaryCableOptions,
        CharacterArchetype, CharacterBaseOptions, CharacterBaseResult, CharacterPaintPreset,
        CharacterPaintResult, CharacterPaintSpec, CharacterPartInput, CharacterPose,
        CharacterSocket, CharacterZoneMaterial, CharacterZoneRule, CharacterZoneTarget, ColorStop,
        ComposeCharacterOptions, ComposedCharacterResult, ExtendedBakeOptions, ExtendedBakedMaps,
        FacialPaintSpec, FoliageCardAsset, FoliageCardKind, FoliageCardOptions,
        GarmentShellOptions, GarmentShellResult, HairAsset, HairGeometryMode, HairOptions,
        HairStyle, HighPolySource, HighToLowBakeOptions, Ktx2Summary, MAX_BAKE_SIZE, MatNode,
        MaterialGraph, MaterialGraphMaps, MaterialGraphOptions, MathOp, MirrorAxis,
        MirrorWeldOptions, MirrorWeldReport, OutputPbrPins, PinType, QuadRetopoOptions,
        QuadRetopoResult, SculptBrushKind, SculptFalloff, SculptNoiseKind, SculptSymmetry,
        SdfBlendOptions, SdfBlendResult, SdfBoolOp, SdfNode, SdfPrimitiveKind, SmartUvOptions,
        SmartUvReport, VoronoiMode, VoxelRemeshOptions, VoxelRemeshResult,
        assembly_export::{AssemblyAtlasOptions, AssemblyAtlasReport, bake_assembly_atlas},
        bake_extended_maps, build_catenary_cable, build_character_base, build_character_hair,
        build_foliage_cards, build_sdf_blend_mesh, compose_skinned_character,
        derived::{LodMethod, simplify_skinned_mesh},
        evaluate_material_graph,
        export::{AlphaMode, EmbeddedTextures, Material, TextureReference},
        extract_garment_shell, inspect_ktx2, mirror_weld_mesh, mossy_carved_stone_graph,
        quad_retopo::{CrossField, compute_cross_field, compute_mesh_cross_field},
        quad_retopo_mesh, stitched_leather_graph,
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
        worn_painted_armor_graph, write_ktx2_bc1, write_ktx2_bc4, write_ktx2_bc5,
    },
    general_bevel::GeneralBevelResult,
    import::{ImportOptions, ImportReport, RepairOptions, RepairReport, RepairStats},
    leaf_blade::{self, LeafBladeParams, LeafStation, LeafTip},
    nurbs::{NurbsCurve, NurbsSurface, coons_patch, gordon_patch},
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
    world_compiler::{
        HlodOptions, ImpostorOptions, NavMeshBakeOptions, OctahedralImpostor, bake_chunk_hlod,
        bake_navmesh, bake_octahedral_impostor, bake_trimesh_bvh,
    },
};
pub use mesh_textures;
pub use mesh_world;

/// Convenient glob import for everyday Mold modeling and engine asset pipelines.
pub mod prelude {
    pub use crate::{
        AlphaMode, AnimationPreset, Assembly, AssemblyAtlasOptions, AssemblyAtlasReport,
        AutoCollisionMode, AutoRigReport, AutoSkinOptions, BakeOptions, BakedMaps, BeltPaintSpec,
        BishopFrame, BishopSweepOptions, BlendMode, BlendSpace2DSample, Bone, BoneCapsule,
        BoneSummary, BooleanKind, BranchGraphEdge, BranchGraphNode, BranchGraphNodeKind,
        BranchGraphParams, BranchGraphStation, BranchNetworkArm, BranchNetworkParams,
        BranchNetworkStation, BuildingRoofParams, BvhNode, CableStyle, CapsuleSweepHit, CarveKind,
        CarvePathOptions, CarvePathReport, CarvePathStats, CatenaryCableOptions, CharacterAnimator,
        CharacterArchetype, CharacterAuditOptions, CharacterAuditReport, CharacterBaseOptions,
        CharacterBaseResult, CharacterPaintPreset, CharacterPaintResult, CharacterPaintSpec,
        CharacterPartInput, CharacterPose, CharacterSkin, CharacterSocket, CharacterZoneMaterial,
        CharacterZoneRule, CharacterZoneTarget, ClearanceClassification, ClearancePairReport,
        ClearanceReport, ClearcoatSpec, Clip, ColliderMesh, ColorStop, ComposeCharacterOptions,
        ComposedCharacterResult, CrossField, CrossfadeState, CutSide, DecalKind, DecalSpec,
        Deformation, DocumentSceneGraph, EdgeId, EmbeddedTextures, EngineAsset, EngineBone,
        EngineInstance, EngineMesh, EngineMorphTarget, EngineScene, ExclusionZone,
        ExtendedBakeOptions, ExtendedBakedMaps, FabrikResult, FaceId, FacialPaintSpec,
        FilePackSource, FoliageCardAsset, FoliageCardKind, FoliageCardOptions, FrondParams,
        Frustum, GarmentShellOptions, GarmentShellResult, GeneralBevelResult, HairAsset,
        HairGeometryMode, HairOptions, HairStyle, HighPolySource, HighToLowBakeOptions,
        HlodOptions, ImportOptions, ImportReport, ImpostorOptions, InstanceBatch,
        InterpolationMode, IsotropicRemeshOptions, IsotropicRemeshReport, IsotropicRemeshStats,
        JointLimit, Ktx2Summary, LeafBladeParams, LeafStation, LeafTip, LeafletArrangement,
        LodMethod, LookAtConfig, LookAtResult, LscmUnwrapOptions, LscmUnwrapReport, MAX_BAKE_SIZE,
        MOLDPAK_FLAG_EXTENDED_MATERIALS, MOLDPAK_FLAG_EXTENDED_SKIN, MOLDPAK_FLAG_INDEXED,
        MOLDPAK_FLAG_WORLD_PHYSICS_NAV, MOLDPAK_HEADER_BYTES, MOLDPAK_MAGIC, MOLDPAK_VERSION,
        MatNode, MateConstraint, Material, MaterialGraph, MaterialGraphMaps, MaterialGraphOptions,
        MaterialPreset, MaterialSynthOptions, MathOp, MemoryPackSource, MirrorAxis,
        MirrorWeightsOptions, MirrorWeightsReport, MirrorWeldOptions, MirrorWeldReport, Model,
        ModularKitOptions, ModularKitOutput, ModularPiece, ModularPieceKind, MoldError, MoldPack,
        MoldPackBuilder, MoldPackHeader, MoldPackIndex, MorphDelta, MorphPreset, MorphTarget,
        NamedHole, NavMesh, NavMeshBakeOptions, NavPathScratch, NavPoly, NavPortal, NurbsCurve,
        NurbsSurface, OctahedralImpostor, OffMeshLink, OutputPbrPins, PackAsset, PackBone,
        PackCollider, PackEntryRef, PackMesh, PackMorphTarget, PackRagdollCapsule, PackScene,
        PackSceneInstance, PackSkin, PackSocket, PackSource, PackSubMesh, PackTexture, PbrMaterial,
        PinType, PlantRosetteParams, PlaybackState, PolyMesh, Pose, PoseReport, PoseStressSample,
        ProfileShape, QuadRetopoOptions, QuadRetopoResult, RagdollOptions, RagdollSpec, RayHit,
        RepairOptions, RepairReport, RepairStats, Result, RetargetOptions, RetargetReport,
        RigPreset, RoofFootprint, RoofStyle, RootFlareLobe, RootFlareParams, RootMotionDelta,
        RootMotionResult, RosetteBlade, ScalarExpr, ScatterOptions, Scene, SceneAsset,
        SceneGlbOptions, SceneGlbSummary, SceneGraph, SceneInstance, SceneNode, SculptBrushKind,
        SculptFalloff, SculptNoiseKind, SculptSymmetry, SdfBlendOptions, SdfBlendResult, SdfBoolOp,
        SdfNode, SdfPrimitiveKind, SkinnedEngineAsset, SmartUvOptions, SmartUvReport,
        SphereCastHit, SpringChainConfig, StairFlightsParams, StairTurn, StairsParams, StlSummary,
        StreamedInstance, StreamingDelta, SubMesh, SynthesizedMaterialMaps, TerrainCorridorParams,
        TerrainFootprintParams, TerrainGradeParams, TerrainNetworkJunction, TerrainNetworkNode,
        TerrainNetworkParams, TerrainRoundedTurn, TerrainSample, TerrainSampleRef,
        TerrainSectionKnot, TerrainStripParams, TerrainTile, TextureReference, ThreeMfSummary,
        ThreeMfUnit, TiledTerrainOptions, TiledTerrainOutput, TopCoatKind, TrimeshBvh,
        TwoBoneIkResult, UvTransform, VertexColorMode, VertexColorOptions, VertexColorReport,
        VertexColorStats, VertexId, VhacdOptions, VoronoiMode, VoxelHeatBindOptions,
        VoxelRemeshOptions, VoxelRemeshResult, WallOpening, WallOpeningPosition, WallPathParams,
        WeightTransferMode, WeightTransferOptions, WeightTransferReport, WorldCapsule,
        WorldPhysicsNav, WorldStreamer, WorldStreamerConfig, animator_from_moldpack_asset,
        animator_from_moldpack_file, attach_rigid_to_bone, attach_rigid_to_bone_by_name,
        audit_character, auto_bind_voxel_heat, bake_assembly_atlas, bake_chunk_hlod,
        bake_extended_maps, bake_navmesh, bake_octahedral_impostor, bake_spring_chain_to_clip,
        bake_trimesh_bvh, bake_vertex_colors, blend_clips_to_clip, blend_poses,
        blend_poses_additive, blend_poses_masked, bridge_unmatched_loops, build_catenary_cable,
        build_character_base, build_character_hair, build_foliage_cards, build_modular_kit,
        build_sdf_blend_mesh, build_tiled_terrain, carve_heightfield_path,
        compose_skinned_character, compute_bishop_frames, compute_cross_field,
        compute_mesh_cross_field, coons_patch, deform_mesh_dqs, evaluate_clip_pose,
        evaluate_material_graph, evaluate_skinned_mesh_for_preview, extract_garment_shell,
        extract_root_motion, fit_ragdoll_capsules, frame_from_translation_euler_deg, gordon_patch,
        inspect_ktx2, inspect_moldpack, inspect_moldpack_index, isotropic_remesh,
        load_moldpack_asset, load_moldpack_scene, mirror_morph_target, mirror_skin_weights,
        mirror_weld_mesh, mossy_carved_stone_graph, pair_symmetric_bone, preset_bones,
        procedural_morph_target_for_skin, quad_retopo_mesh, read_moldpack, retarget_clip,
        sample_pose_cubic, simplify_skinned_mesh, skin_matrices_for_pose, solve_fabrik_ik,
        solve_two_bone_ik, stitch_navmesh_chunks, stitched_leather_graph, sweep_bishop_3d,
        synthesize_character_pbr, transfer_skin_weights, world_streamer_from_moldpack_file,
        worn_painted_armor_graph, write_ktx2_bc1, write_ktx2_bc4, write_ktx2_bc5,
    };
}
