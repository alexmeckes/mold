//! Ergonomic fluent [`Model`] builder for procedural CAD and game-asset pipelines.

use crate::{
    engine::{EngineAsset, PbrMaterial, build_engine_asset, export_glb_bundle, mesh_to_obj_string},
    error::{MoldError, Result},
    rig::{SkinnedEngineAsset, build_skinned_engine_asset},
};
use mesh_document::{
    Command, Document, EntityKind, EntityRef, ExecutionFailure, Executor, SelectionOperation,
    program::{Source, Target},
};
use mesh_model::{
    BooleanKind, EdgeId, FaceId, FaceShading, Operation, OperationPlan, PolyFace, PolyMesh,
    Primitive, Profile, ProfileHole as NamedHole, ProfileShape, RegionAttributePolicy, VertexId,
    arap_deform::{Handle as ArapHandle, Params as ArapParams, VolumeParams as ArapVolumeParams},
    bishop_frame::{BishopSweepOptions, sweep_bishop_3d as kernel_sweep_bishop_3d},
    boolean::CutSide,
    branch_graph::BranchGraphParams,
    branch_network::BranchNetworkParams,
    building_roof::BuildingRoofParams,
    character_skin::{
        self, AnimationPreset, AutoSkinOptions, Clip, MorphPreset, PoseKey, RigPreset,
        VoxelHeatBindOptions,
    },
    character_weights::{self, WeightNormalization, WeightSmooth},
    collision::{AutoCollisionMode, VhacdOptions, decompose_convex_vhacd, fit_collision},
    deform::Deformation,
    frond::FrondParams,
    game::{
        BakeOptions, BakedMaps, CatenaryCableOptions, CharacterBaseOptions, CharacterBaseResult,
        CharacterPaintResult, CharacterPaintSpec, Edit as GameEdit, ExtendedBakeOptions,
        ExtendedBakedMaps, FoliageCardOptions, GameOperation, GarmentShellOptions,
        GarmentShellResult, HairOptions, HeightfieldDiagonal, HighPolySource, HighToLowBakeOptions,
        MaterialGraph, MaterialGraphMaps, MaterialGraphOptions, MirrorWeldOptions,
        MirrorWeldReport, QuadRetopoOptions, QuadRetopoResult, SculptBrushKind, SculptFalloff,
        SculptNoiseKind, SculptSymmetry, SdfBlendOptions, SdfBlendResult, SdfNode, SmartUvOptions,
        SmartUvReport, Surface, VoxelRemeshOptions, VoxelRemeshResult,
        bake_extended_maps as kernel_bake_extended_maps, bake_high_to_low, bake_procedural_maps,
        build_catenary_cable, build_character_base, build_character_hair, build_foliage_cards,
        build_sdf_blend_mesh,
        derived::{
            LodAssessmentOptions, LodMethod, LodOptions, assess_lods, lod_chain_with_options,
            simplify_skinned_mesh,
        },
        evaluate_material_graph as kernel_evaluate_material_graph,
        export::{
            AlphaMode, EmbeddedTextures, Material, Options as ExportOptions, TextureReference,
        },
        extract_garment_shell, mirror_weld_mesh, quad_retopo_mesh, shell_closed_solid,
        synth::{
            MaterialSynthOptions, SynthesizedMaterialMaps, apply_synthesized_maps_to_material,
            synthesize_pbr_material,
        },
        synthesize_character_pbr,
        uv::{
            inspect_smart_uv_report,
            lscm::{LscmUnwrapOptions, LscmUnwrapReport, unwrap_lscm_and_pack_all},
            smart_unwrap_and_pack,
        },
        voxel_remesh_mesh,
    },
    general_bevel::{GeneralBevelResult, general_bevel_edges},
    import::{
        ImportOptions, ImportReport, RepairOptions, RepairStats, import_3mf,
        import_bytes as import_mesh_bytes, import_glb, import_obj, import_stl, repair_mesh,
    },
    leaf_blade::LeafBladeParams,
    plant_rosette::PlantRosetteParams,
    queries::{BoundsMode, Query},
    remesh::{IsotropicRemeshOptions, IsotropicRemeshStats, isotropic_remesh},
    root_flare::RootFlareParams,
    shading::auto_smooth_edges,
    stair_flights::StairFlightsParams,
    stairs::StairsParams,
    terrain_footprint::TerrainFootprintParams,
    terrain_grade::TerrainGradeParams,
    terrain_strip::TerrainStripParams,
    threemf::ThreeMfUnit,
    vcolor::{
        CarvePathOptions, CarvePathStats, VertexColorOptions, VertexColorStats, bake_vertex_colors,
        carve_heightfield_path,
    },
    wall_path::WallPathParams,
    world_compiler::{
        NavMeshBakeOptions, bake_navmesh as kernel_bake_navmesh,
        bake_trimesh_bvh as kernel_bake_trimesh_bvh,
    },
};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

const IDENTITY_F32: [[f32; 3]; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
const MAX_TRIANGULATE_FACES_BATCH: usize = 256;

/// Pure-CPU reference executor that consumes the already-validated reference output from planning.
struct ReferenceExecutor;

impl Executor for ReferenceExecutor {
    fn backend_name(&self) -> &str {
        "mold-reference"
    }

    fn execute(&mut self, plan: &OperationPlan) -> std::result::Result<PolyMesh, String> {
        self.execute_detailed(plan).map_err(|e| e.to_string())
    }

    fn execute_detailed(
        &mut self,
        plan: &OperationPlan,
    ) -> std::result::Result<PolyMesh, ExecutionFailure> {
        mesh_model::evaluate_reference(plan).map_err(ExecutionFailure::Model)
    }

    fn accepts_reference_output(&self) -> bool {
        true
    }

    fn execute_planned(
        &mut self,
        plan: &OperationPlan,
        reference_output: Option<PolyMesh>,
    ) -> std::result::Result<PolyMesh, ExecutionFailure> {
        match reference_output {
            Some(mesh) => Ok(mesh),
            None => self.execute_detailed(plan),
        }
    }
}

#[derive(Clone, Debug)]
struct ModelLod {
    level: usize,
    mesh: PolyMesh,
    max_distance_error: f32,
    max_normal_error_deg: f32,
}

#[derive(Clone, Debug)]
struct ModelCollider {
    name: String,
    kind: String,
    mesh: PolyMesh,
}

/// High-level fluent modeling document combining Mold's validated polygon kernel,
/// atomic undo/redo history, PBR material slots, smart UV unwrapping, QEM LOD chains,
/// physics collision fitting, and direct GPU-ready [`EngineAsset`] export.
pub struct Model {
    document: Document,
    next_request: u64,
    materials: BTreeMap<u32, Material>,
    material_names: BTreeMap<String, u32>,
    lods: Vec<ModelLod>,
    colliders: Vec<ModelCollider>,
    last_uv_report: Option<SmartUvReport>,
    last_containment: Option<f32>,
    baked_maps: Option<BakedMaps>,
    embedded_textures: EmbeddedTextures,
    pub(crate) skin: Option<character_skin::Definition>,
}

impl Default for Model {
    fn default() -> Self {
        Self::new()
    }
}

impl Model {
    /// Create an empty validated model with no vertices or faces.
    pub fn new() -> Self {
        let document = Document::new(PolyMesh::default())
            .expect("empty PolyMesh document construction cannot fail");
        Self {
            document,
            next_request: 0,
            materials: BTreeMap::new(),
            material_names: BTreeMap::new(),
            lods: Vec::new(),
            colliders: Vec::new(),
            last_uv_report: None,
            last_containment: None,
            baked_maps: None,
            embedded_textures: EmbeddedTextures::new(),
            skin: None,
        }
    }

    /// Construct a centered axis-aligned box with dimensions `[sx, sy, sz]`.
    pub fn box_solid(size: [f32; 3]) -> Result<Self> {
        let mut model = Self::new();
        model.commit_operation("box_solid", Operation::Primitive(Primitive::Box { size }))?;
        Ok(model)
    }

    /// Construct a centered Z-aligned cylinder.
    pub fn cylinder(radius: f32, height: f32, segments: u32) -> Result<Self> {
        let mut model = Self::new();
        model.commit_operation(
            "cylinder",
            Operation::Primitive(Primitive::Cylinder {
                radius,
                height,
                segments,
            }),
        )?;
        Ok(model)
    }

    /// Construct a centered UV sphere.
    pub fn sphere(radius: f32, segments: u32, rings: u32) -> Result<Self> {
        let mut model = Self::new();
        model.commit_operation(
            "sphere",
            Operation::Primitive(Primitive::Sphere {
                radius,
                segments,
                rings,
            }),
        )?;
        Ok(model)
    }

    /// Construct a centered Z-aligned capsule with hemispherical end caps.
    pub fn capsule(radius: f32, cylinder_height: f32, segments: u32, rings: u32) -> Result<Self> {
        let mut model = Self::new();
        model.commit_operation(
            "capsule",
            Operation::Primitive(Primitive::Capsule {
                radius,
                cylinder_height,
                segments,
                hemisphere_rings: rings,
            }),
        )?;
        Ok(model)
    }

    /// Construct a centered torus lying in the XY plane.
    pub fn torus(
        major_radius: f32,
        minor_radius: f32,
        major_segments: u32,
        minor_segments: u32,
    ) -> Result<Self> {
        let mut model = Self::new();
        model.commit_operation(
            "torus",
            Operation::Primitive(Primitive::Torus {
                major_radius,
                minor_radius,
                segments: major_segments,
                minor_segments,
            }),
        )?;
        Ok(model)
    }

    /// Build a 2D planar profile (`outer` with optional `holes`) on `z = 0` and extrude it
    /// along `+Z` by `height` into a watertight 3D solid in one atomic transaction.
    pub fn sketch_extrude(outer: ProfileShape, holes: Vec<NamedHole>, height: f32) -> Result<Self> {
        if !height.is_finite() || height <= 0.0 {
            return Err(MoldError::InvalidArgument(
                "sketch_extrude height must be finite and positive".into(),
            ));
        }
        let mut model = Self::new();
        let profile = Profile { outer, holes };
        let commands = vec![
            Command::Operation {
                operation: Operation::AppendProfile { profile },
                output_prefix: Some("_sketch_profile".into()),
            },
            Command::ApplyToSelection {
                name: "$_sketch_profile.faces".into(),
                operation: SelectionOperation::ExtrudeProfile { height },
                output_prefix: None,
            },
        ];
        model.commit_commands("sketch_extrude", commands)?;
        Ok(model)
    }

    /// Revolve an ordered 2D `[radius, z]` contour around the `+Z` axis by `angle_deg` degrees
    /// into a solid of revolution in one atomic transaction.
    pub fn revolve(profile: &[[f32; 2]], segments: u32, angle_deg: f32) -> Result<Self> {
        let mut pts = profile.to_vec();
        if pts.len() >= 4 && pts.first() == pts.last() {
            pts.pop();
        }
        if !(3..=64).contains(&pts.len()) {
            return Err(MoldError::InvalidArgument(format!(
                "revolve requires 3..=64 contour points (got {})",
                pts.len()
            )));
        }
        let mut has_positive_radius = false;
        for (idx, p) in pts.iter().enumerate() {
            if !p[0].is_finite() || !p[1].is_finite() {
                return Err(MoldError::InvalidArgument(format!(
                    "revolve profile[{idx}] must be finite"
                )));
            }
            if p[0] < 0.0 {
                return Err(MoldError::InvalidArgument(format!(
                    "revolve profile[{idx}] radius must be >= 0.0 (got {})",
                    p[0]
                )));
            }
            if p[0] > 0.0 {
                has_positive_radius = true;
            }
        }
        if !has_positive_radius {
            return Err(MoldError::InvalidArgument(
                "revolve requires at least one contour point with radius > 0.0".into(),
            ));
        }
        if !(3..=64).contains(&segments) {
            return Err(MoldError::InvalidArgument(
                "revolve segments must be in 3..=64".into(),
            ));
        }
        if !angle_deg.is_finite()
            || angle_deg <= 0.0
            || angle_deg > 360.0
            || angle_deg / (segments as f32) >= 180.0
        {
            return Err(MoldError::InvalidArgument(
                "revolve angle_deg must be in (0, 360] with angular step < 180 degrees".into(),
            ));
        }

        let mut model = Self::new();
        let profile_ref = "$_revolve_profile.faces".to_owned();
        let xy_to_xz: [[f32; 3]; 3] = [[1.0, 0.0, 0.0], [0.0, 0.0, -1.0], [0.0, 1.0, 0.0]];
        let commands = vec![
            Command::Operation {
                operation: Operation::AppendProfile {
                    profile: Profile {
                        outer: ProfileShape::Polygon { points: pts },
                        holes: Vec::new(),
                    },
                },
                output_prefix: Some("_revolve_profile".into()),
            },
            Command::ApplyToTarget {
                target: Target {
                    source: Source::Vertices {
                        target: Box::new(Target {
                            source: Source::Named {
                                name: profile_ref.clone(),
                            },
                            entity_kind: EntityKind::Face,
                            min_count: 1,
                            max_count: 1,
                        }),
                    },
                    entity_kind: EntityKind::Vertex,
                    min_count: 3,
                    max_count: 64,
                },
                operation: SelectionOperation::Transform {
                    matrix: xy_to_xz,
                    offset: [0.0, 0.0, 0.0],
                },
                output_prefix: None,
            },
            Command::ApplyToSelection {
                name: profile_ref,
                operation: SelectionOperation::Revolve {
                    axis_origin: [0.0, 0.0, 0.0],
                    axis_direction: [0.0, 0.0, 1.0],
                    angle_degrees: angle_deg,
                    segments,
                },
                output_prefix: None,
            },
        ];
        model.commit_commands("revolve", commands)?;
        Ok(model)
    }

    /// Construct joined orthogonal architectural walls with optional door/window openings.
    pub fn wall_path(params: WallPathParams) -> Result<Self> {
        let mut model = Self::new();
        model.commit_operation("wall_path", Operation::WallPath { params })?;
        Ok(model)
    }

    /// Construct a straight solid staircase with authored level landings.
    pub fn stairs(params: StairsParams) -> Result<Self> {
        let mut model = Self::new();
        model.commit_operation("stairs", Operation::Stairs { params })?;
        Ok(model)
    }

    /// Construct a joined two-flight turning staircase solid with landings.
    pub fn stair_flights(params: StairFlightsParams) -> Result<Self> {
        let mut model = Self::new();
        model.commit_operation("stair_flights", Operation::StairFlights { params })?;
        Ok(model)
    }

    /// Construct a footprint-driven shed, gable, or hip roof solid with eaves and overhang.
    pub fn building_roof(params: BuildingRoofParams) -> Result<Self> {
        let mut model = Self::new();
        model.commit_operation("building_roof", Operation::BuildingRoof { params })?;
        Ok(model)
    }

    /// Construct a capped, shared-topology planar Y branch network solid.
    pub fn branch_network(params: BranchNetworkParams) -> Result<Self> {
        let mut model = Self::new();
        model.commit_operation("branch_network", Operation::BranchNetwork { params })?;
        Ok(model)
    }

    /// Construct an acyclic 3D branch graph with shared local-planar forks and collars.
    pub fn branch_graph(params: BranchGraphParams) -> Result<Self> {
        let mut model = Self::new();
        model.commit_operation("branch_graph", Operation::BranchGraph { params })?;
        Ok(model)
    }

    /// Construct a deterministic sampled leaf blade sheet.
    pub fn leaf_blade(params: LeafBladeParams) -> Result<Self> {
        let mut model = Self::new();
        model.commit_operation("leaf_blade", Operation::LeafBlade { params })?;
        Ok(model)
    }

    /// Construct a joined open frond sheet with edge-attached leaflets.
    pub fn frond(params: FrondParams) -> Result<Self> {
        let mut model = Self::new();
        model.commit_operation("frond", Operation::Frond { params })?;
        Ok(model)
    }

    /// Construct a plant rosette disk with blades welded along shared root edges.
    pub fn plant_rosette(params: PlantRosetteParams) -> Result<Self> {
        let mut model = Self::new();
        model.commit_operation("plant_rosette", Operation::PlantRosette { params })?;
        Ok(model)
    }

    /// Construct a sampled star-shaped tree root flare buttress joined to a trunk collar.
    pub fn root_flare(params: RootFlareParams) -> Result<Self> {
        let mut model = Self::new();
        model.commit_operation("root_flare", Operation::RootFlare { params })?;
        Ok(model)
    }

    /// Construct an explicitly sampled XY terrain heightfield mesh with optional solid base elevation.
    pub fn heightfield(
        size: [f32; 2],
        divisions: [u32; 2],
        heights: Vec<f32>,
        base: Option<f32>,
    ) -> Result<Self> {
        let mut model = Self::new();
        model.commit_operation(
            "heightfield",
            Operation::Game(GameOperation::Create {
                surface: Surface::Heightfield {
                    size,
                    divisions,
                    heights,
                    diagonal: HeightfieldDiagonal::SouthwestNortheast,
                    base,
                },
                origin: [0.0, 0.0, 0.0],
                material: 0,
            }),
        )?;
        Ok(model)
    }

    /// Construct a gravity-sagging catenary cable (`SmoothTube`) or interlocking chain
    /// (`ChainLinks`) between `options.start` and `options.end`.
    pub fn catenary_cable(options: &CatenaryCableOptions) -> Result<Self> {
        let mesh = build_catenary_cable(options)?;
        let mut model = Self::new();
        model.commit_operation(
            "catenary_cable",
            Operation::Game(GameOperation::LoadMesh {
                mesh: Box::new(mesh),
                replace: true,
                allow_self_intersections: false,
            }),
        )?;
        Ok(model)
    }

    /// Sweep a closed 2D profile along an arbitrary 3D path using Rotation-Minimizing (Bishop)
    /// frames (`<= 1024` stations), with optional scale/twist curves, miter clamping, and end-caps.
    pub fn sweep_bishop_3d(
        profile_2d: &[[f32; 2]],
        path_3d: &[[f32; 3]],
        options: &BishopSweepOptions,
    ) -> Result<Self> {
        let mesh = kernel_sweep_bishop_3d(profile_2d, path_3d, options)?;
        let mut model = Self::new();
        model.commit_operation(
            "sweep_bishop_3d",
            Operation::Game(GameOperation::LoadMesh {
                mesh: Box::new(mesh),
                replace: true,
                allow_self_intersections: false,
            }),
        )?;
        Ok(model)
    }

    /// Construct an alpha-cutout botanical foliage card cluster with its `AlphaMode::Mask`
    /// double-sided PBR material at slot 0 and embedded RGBA PNG texture ready for immediate
    /// `.glb` export.
    pub fn foliage_cards(options: &FoliageCardOptions) -> Result<Self> {
        let asset = build_foliage_cards(options)?;
        let mut model = Self::new();
        model.commit_operation(
            "foliage_cards",
            Operation::Game(GameOperation::LoadMesh {
                mesh: Box::new(asset.mesh),
                replace: true,
                allow_self_intersections: false,
            }),
        )?;
        let mat_name = asset
            .material
            .name
            .clone()
            .unwrap_or_else(|| "foliage_cards".to_owned());
        model.materials.insert(0, asset.material);
        model.material_names.insert(mat_name, 0);
        model.embedded_textures = asset.embedded_textures;
        Ok(model)
    }

    /// Construct procedural character hair, beard, eyebrows, or fur (`AlphaCards` with embedded
    /// RGBA PNG cutout texture or watertight `StylizedClumps`), optionally snapping roots onto
    /// `target_surface`.
    pub fn character_hair(options: HairOptions, target_surface: Option<&Model>) -> Result<Self> {
        let asset = build_character_hair(&options, target_surface.map(Model::mesh))?;
        let mut model = Self::new();
        model.commit_operation(
            "character_hair",
            Operation::Game(GameOperation::LoadMesh {
                mesh: Box::new(asset.mesh),
                replace: true,
                allow_self_intersections: asset.is_alpha_masked,
            }),
        )?;
        let mat_name = asset
            .material
            .name
            .clone()
            .unwrap_or_else(|| format!("hair_{}", asset.style.as_str()));
        model.materials.insert(0, asset.material);
        model.material_names.insert(mat_name, 0);
        model.embedded_textures = asset.embedded_textures;
        Ok(model)
    }

    /// Sculpt a watertight, closed 2-manifold organic mesh from smooth-blended implicit SDF
    /// primitives (`Sphere`, tapered `Capsule`, `Ellipsoid`, `RoundedBox`, `Torus`) and register
    /// every node `label` as a named face selection on the resulting [`Model`].
    pub fn sdf_sculpt_with_result(
        nodes: &[SdfNode],
        options: SdfBlendOptions,
    ) -> Result<(Self, SdfBlendResult)> {
        let res = build_sdf_blend_mesh(nodes, &options)?;
        let mut model = Self::new();
        let mut commands = Vec::with_capacity(1 + res.node_labels.len());
        commands.push(Command::Operation {
            operation: Operation::Game(GameOperation::LoadMesh {
                mesh: Box::new(res.mesh.clone()),
                replace: true,
                allow_self_intersections: false,
            }),
            output_prefix: None,
        });
        for (lbl, faces) in &res.node_labels {
            if !faces.is_empty() {
                commands.push(Command::SetSelection {
                    name: lbl.clone(),
                    selection: mesh_document::Selection::faces(faces.clone()),
                });
            }
        }
        model.commit_commands("sdf_sculpt", commands)?;
        Ok((model, res))
    }

    /// Sculpt a watertight organic mesh from smooth-blended implicit SDF primitives.
    pub fn sdf_sculpt(nodes: &[SdfNode], options: SdfBlendOptions) -> Result<Self> {
        Ok(Self::sdf_sculpt_with_result(nodes, options)?.0)
    }

    /// Build a parametric organic character base mesh (`Heroic`, `Stylized`, `Athletic`, `Stout`,
    /// or `Quadruped` in `APose` or `TPose`), loading it into a fresh [`Model`] with every
    /// anatomical face role (`$head`, `$torso`, `$pelvis`, `$arm_l`, etc.) registered as a named
    /// face selection, and returning both the [`Model`] and its full [`CharacterBaseResult`]
    /// (including `role_faces`, `sockets`, and `symmetry_error`).
    pub fn character_base(options: CharacterBaseOptions) -> Result<(Self, CharacterBaseResult)> {
        let res = build_character_base(&options)?;
        let mut model = Self::new();
        let mut commands = Vec::with_capacity(1 + res.role_faces.len());
        commands.push(Command::Operation {
            operation: Operation::Game(GameOperation::LoadMesh {
                mesh: Box::new(res.mesh.clone()),
                replace: true,
                allow_self_intersections: false,
            }),
            output_prefix: None,
        });
        for (role, faces) in &res.role_faces {
            if !faces.is_empty() {
                commands.push(Command::SetSelection {
                    name: role.clone(),
                    selection: mesh_document::Selection::faces(faces.clone()),
                });
            }
        }
        model.commit_commands("character_base", commands)?;
        Ok((model, res))
    }

    /// Extract a watertight, zero-poke-through double-walled garment shell offset strictly outward
    /// from `faces` on this body model, returning the new garment [`Model`] and
    /// [`GarmentShellResult`].
    pub fn extract_garment_shell_with_result(
        &self,
        faces: &[FaceId],
        options: GarmentShellOptions,
    ) -> Result<(Self, GarmentShellResult)> {
        let res = extract_garment_shell(self.mesh(), faces, &options)?;
        let mut model = Self::new();
        model.commit_operation(
            "extract_garment_shell",
            Operation::Game(GameOperation::LoadMesh {
                mesh: Box::new(res.mesh.clone()),
                replace: true,
                allow_self_intersections: false,
            }),
        )?;
        Ok((model, res))
    }

    /// Extract a watertight, zero-poke-through double-walled garment shell offset strictly outward
    /// from `faces` on this body model.
    pub fn extract_garment_shell(
        &self,
        faces: &[FaceId],
        options: GarmentShellOptions,
    ) -> Result<Self> {
        Ok(self.extract_garment_shell_with_result(faces, options)?.0)
    }

    /// Mirror this model across a cardinal symmetry plane (`axis == 0.0`), welding vertices on
    /// the symmetry seam, removing interior center-cap faces, and committing atomically with full
    /// undo/redo support.
    pub fn mirror_weld(&mut self, options: MirrorWeldOptions) -> Result<MirrorWeldReport> {
        if self.mesh().faces.is_empty() || self.mesh().vertices.is_empty() {
            return Err(MoldError::InvalidArgument(
                "mirror_weld requires a non-empty mesh".into(),
            ));
        }
        let report = mirror_weld_mesh(self.mesh(), &options)?;
        self.commit_operation(
            "mirror_weld",
            Operation::Game(GameOperation::LoadMesh {
                mesh: Box::new(report.mesh.clone()),
                replace: true,
                allow_self_intersections: false,
            }),
        )?;
        Ok(report)
    }

    /// Restore a validated [`Model`] from a `GEOMBIN1` binary checkpoint (v1 or v2).
    pub fn from_binary(bytes: &[u8]) -> Result<Self> {
        let document = Document::from_binary(bytes)?;
        Ok(Self {
            document,
            next_request: 0,
            materials: BTreeMap::new(),
            material_names: BTreeMap::new(),
            lods: Vec::new(),
            colliders: Vec::new(),
            last_uv_report: None,
            last_containment: None,
            baked_maps: None,
            embedded_textures: EmbeddedTextures::new(),
            skin: None,
        })
    }

    /// Import a Wavefront `.obj` string into a validated [`Model`].
    pub fn from_obj_str(text: &str, options: ImportOptions) -> Result<Self> {
        let report = import_obj(text, &options)?;
        Self::from_import_report(report)
    }

    /// Read and import a Wavefront `.obj` file from disk into a validated [`Model`].
    pub fn from_obj_file(path: impl AsRef<Path>, options: ImportOptions) -> Result<Self> {
        let text = std::fs::read_to_string(path.as_ref())?;
        Self::from_obj_str(&text, options)
    }

    /// Import binary or ASCII STL bytes into a validated [`Model`].
    pub fn from_stl_bytes(bytes: &[u8], options: ImportOptions) -> Result<Self> {
        let report = import_stl(bytes, &options)?;
        Self::from_import_report(report)
    }

    /// Read and import a binary or ASCII `.stl` file from disk into a validated [`Model`].
    pub fn from_stl_file(path: impl AsRef<Path>, options: ImportOptions) -> Result<Self> {
        let bytes = std::fs::read(path.as_ref())?;
        Self::from_stl_bytes(&bytes, options)
    }

    /// Import raw mesh bytes (`.obj`, `.stl`, `.3mf`, or `.glb`) with an optional format hint
    /// (`"obj"`, `"stl"`, `"3mf"`, or `"glb"`; `None` auto-detects from content), preserving PBR
    /// materials, UV0 coordinates, embedded PNG textures, and glTF 2.0 skinning/morph/animation
    /// data when present.
    pub fn import_bytes(
        bytes: &[u8],
        format_hint: Option<&str>,
        options: ImportOptions,
    ) -> Result<Self> {
        let report = import_mesh_bytes(bytes, format_hint, &options)?;
        Self::from_import_report(report)
    }

    /// Read and import a `.obj`, `.stl`, `.3mf`, or `.glb` file from disk, auto-detecting the
    /// format from its extension or content.
    pub fn import_file(path: impl AsRef<Path>, options: ImportOptions) -> Result<Self> {
        let path = path.as_ref();
        let bytes = std::fs::read(path)?;
        let hint = path.extension().and_then(|e| e.to_str());
        Self::import_bytes(&bytes, hint, options)
    }

    /// Import a glTF 2.0 binary (`.glb`) buffer into a validated [`Model`], preserving named PBR
    /// material definitions, UV0 coordinates, embedded PNG textures, skeletal skins, morph targets,
    /// and animation clips.
    pub fn from_glb_bytes(bytes: &[u8], options: ImportOptions) -> Result<Self> {
        let report = import_glb(bytes, &options)?;
        Self::from_import_report(report)
    }

    /// Read and import a glTF 2.0 binary (`.glb`) file from disk into a validated [`Model`].
    pub fn from_glb_file(path: impl AsRef<Path>, options: ImportOptions) -> Result<Self> {
        let bytes = std::fs::read(path.as_ref())?;
        Self::from_glb_bytes(&bytes, options)
    }

    /// Import a 3MF (`.3mf`) OPC/PKZIP archive into a validated [`Model`], preserving base
    /// materials and applying `<build>` item transforms.
    pub fn from_3mf_bytes(bytes: &[u8], options: ImportOptions) -> Result<Self> {
        let report = import_3mf(bytes, &options)?;
        Self::from_import_report(report)
    }

    /// Read and import a 3MF (`.3mf`) file from disk into a validated [`Model`].
    pub fn from_3mf_file(path: impl AsRef<Path>, options: ImportOptions) -> Result<Self> {
        let bytes = std::fs::read(path.as_ref())?;
        Self::from_3mf_bytes(&bytes, options)
    }

    /// Repair mesh defects (vertex welding, degenerate/duplicate face cleanup, consistent outward
    /// winding, and boundary hole filling) in one atomic undoable transaction.
    pub fn repair(mut self, options: RepairOptions) -> Result<Self> {
        self.apply_operation(Operation::Game(GameOperation::RepairMesh { options }))?;
        Ok(self)
    }

    /// Repair mesh defects using [`RepairOptions::default`].
    pub fn repair_default(self) -> Result<Self> {
        self.repair(RepairOptions::default())
    }

    /// Preview mesh repair statistics without mutating this model.
    pub fn inspect_repair(&self, options: &RepairOptions) -> Result<RepairStats> {
        Ok(repair_mesh(self.mesh(), options)?.stats)
    }

    /// Re-triangulate the active mesh into near-equilateral triangles with uniform target edge
    /// length while preserving sharp features (`feature_angle_deg`) and material slots.
    ///
    /// Commits atomically through the document transaction log with full undo/redo support,
    /// resetting stale derived caches (LODs, colliders, baked maps, and skin binding).
    pub fn remesh_with_report(
        &mut self,
        options: IsotropicRemeshOptions,
    ) -> Result<IsotropicRemeshStats> {
        if self.mesh().faces.is_empty() || self.mesh().vertices.is_empty() {
            return Err(MoldError::InvalidArgument(
                "remesh requires a non-empty mesh".into(),
            ));
        }
        let report = isotropic_remesh(self.mesh(), &options)?;
        self.commit_operation(
            "remesh",
            Operation::Game(GameOperation::LoadMesh {
                mesh: Box::new(report.mesh),
                replace: true,
                allow_self_intersections: false,
            }),
        )?;
        Ok(report.stats)
    }

    /// Re-triangulate the active mesh into near-equilateral triangles with uniform target edge
    /// length, committing atomically with full undo/redo support.
    pub fn remesh(&mut self, options: IsotropicRemeshOptions) -> Result<&mut Self> {
        let _stats = self.remesh_with_report(options)?;
        Ok(self)
    }

    /// Retopologize the active mesh into a validated quad-dominant organic mesh using
    /// curvature-aligned triangle pairing, optional X-symmetry coupling, and local coplanarity
    /// projection.
    ///
    /// Commits atomically through the document transaction log with full undo/redo support.
    /// When the model is rigged, active skin weights, skeleton bones, and animation clips are
    /// cleanly re-transferred onto the retopologized mesh; preserved UV0 coordinates and embedded
    /// PBR textures are kept.
    pub fn quad_retopo(&mut self, options: &QuadRetopoOptions) -> Result<QuadRetopoResult> {
        if self.mesh().faces.is_empty() || self.mesh().vertices.is_empty() {
            return Err(MoldError::InvalidArgument(
                "quad_retopo requires a non-empty mesh".into(),
            ));
        }
        let prev_mesh = self.mesh().clone();
        let prev_skin = self.skin.clone();
        let prev_textures = self.embedded_textures.clone();
        let result = quad_retopo_mesh(self.mesh(), options)?;
        self.commit_operation(
            "quad_retopo",
            Operation::Game(GameOperation::LoadMesh {
                mesh: Box::new(result.mesh.clone()),
                replace: true,
                allow_self_intersections: false,
            }),
        )?;
        self.embedded_textures = prev_textures;
        self.prune_unused_embedded_textures();
        if let Some(ref old_skin) = prev_skin {
            let (transferred, _) = character_skin::transfer_skin_weights(
                &prev_mesh,
                old_skin,
                self.mesh(),
                self.revision(),
                &character_skin::WeightTransferOptions::default(),
            )?;
            self.skin = Some(transferred);
        }
        Ok(result)
    }

    /// Translate all vertices of the model by `offset`.
    pub fn translate(mut self, offset: [f32; 3]) -> Result<Self> {
        if offset.iter().any(|v| !v.is_finite()) {
            return Err(MoldError::InvalidArgument(
                "translate offset must be finite".into(),
            ));
        }
        let vertices = self.all_vertices("translate")?;
        self.commit_operation(
            "translate",
            Operation::Transform {
                vertices,
                matrix: IDENTITY_F32,
                offset,
            },
        )?;
        Ok(self)
    }

    /// Rotate all vertices around the world origin by XYZ Euler angles `[rx, ry, rz]` in degrees
    /// (intrinsic/extrinsic composition `Rz * Ry * Rx`).
    pub fn rotate_xyz_deg(mut self, angles_deg: [f32; 3]) -> Result<Self> {
        if angles_deg.iter().any(|v| !v.is_finite()) {
            return Err(MoldError::InvalidArgument(
                "rotate_xyz_deg angles must be finite".into(),
            ));
        }
        let vertices = self.all_vertices("rotate_xyz_deg")?;
        let rot = euler_xyz_matrix_f64(angles_deg.map(f64::from));
        let matrix = to_f32_mat3(rot)?;
        self.commit_operation(
            "rotate_xyz_deg",
            Operation::Transform {
                vertices,
                matrix,
                offset: [0.0, 0.0, 0.0],
            },
        )?;
        Ok(self)
    }

    /// Scale all vertices about the world origin by positive finite factors `[sx, sy, sz]`.
    pub fn scale(mut self, factors: [f32; 3]) -> Result<Self> {
        if factors.iter().any(|v| !v.is_finite() || *v <= 0.0) {
            return Err(MoldError::InvalidArgument(
                "scale factors must be finite and positive".into(),
            ));
        }
        let vertices = self.all_vertices("scale")?;
        let matrix = [
            [factors[0], 0.0, 0.0],
            [0.0, factors[1], 0.0],
            [0.0, 0.0, factors[2]],
        ];
        self.commit_operation(
            "scale",
            Operation::Transform {
                vertices,
                matrix,
                offset: [0.0, 0.0, 0.0],
            },
        )?;
        Ok(self)
    }

    /// Apply exact 45-degree planar cap chamfers of `width` to top (`+Z`) and bottom (`-Z`)
    /// horizontal outer cap faces.
    ///
    /// Uses [`RegionAttributePolicy::GeneratedChartsOuterOnly`] when a cap contains holes so
    /// interior holes remain untouched at their authored positions and diameters, and
    /// [`RegionAttributePolicy::GeneratedCharts`] on unholed caps.
    pub fn chamfer_outer_caps(mut self, width: f32) -> Result<Self> {
        if !width.is_finite() || width <= 0.0 {
            return Err(MoldError::InvalidArgument(
                "chamfer_outer_caps width must be finite and positive".into(),
            ));
        }
        let source = self.mesh();
        if source.faces.is_empty() {
            return Err(MoldError::InvalidArgument(
                "chamfer_outer_caps requires a non-empty mesh".into(),
            ));
        }

        let top = mesh_model::select_faces_by_normal(source, [0.0, 0.0, 1.0], 0.999)?;
        let bottom = mesh_model::select_faces_by_normal(source, [0.0, 0.0, -1.0], 0.999)?;
        let mut candidate_set = BTreeSet::new();
        for fid in top.into_iter().chain(bottom) {
            if let Some(face) = source.faces.get(&fid)
                && face.quad_diagonal.is_none()
                && face_outer_ring(face).len() >= 3
            {
                candidate_set.insert(fid);
            }
        }
        if candidate_set.is_empty() {
            return Err(MoldError::InvalidArgument(
                "chamfer_outer_caps found no horizontal planar cap faces".into(),
            ));
        }

        let mut candidate_faces: Vec<FaceId> = candidate_set.into_iter().collect();
        candidate_faces.sort_by(|a, b| {
            let fa = &source.faces[a];
            let fb = &source.faces[b];
            let holes_a = !fa.hole_starts.is_empty();
            let holes_b = !fb.hole_starts.is_empty();
            let len_a = face_outer_ring(fa).len();
            let len_b = face_outer_ring(fb).len();
            let area_a = face_area_and_normal_f64(source, *a).map_or(0.0, |(area, _)| area);
            let area_b = face_area_and_normal_f64(source, *b).map_or(0.0, |(area, _)| area);
            holes_b
                .cmp(&holes_a)
                .then_with(|| len_b.cmp(&len_a))
                .then_with(|| area_b.total_cmp(&area_a))
                .then_with(|| a.cmp(b))
        });

        let mut working = source.clone();
        let mut used_outer_verts = BTreeSet::<VertexId>::new();
        let mut commands = Vec::<Command>::new();

        for fid in candidate_faces {
            let Some(face) = working.faces.get(&fid) else {
                continue;
            };
            if face.quad_diagonal.is_some() {
                continue;
            }
            let has_holes = !face.hole_starts.is_empty();
            let outer_verts = face_outer_ring(face).to_vec();
            if outer_verts.len() < 3 || outer_verts.iter().any(|v| used_outer_verts.contains(v)) {
                continue;
            }
            let Ok((_, n_face)) = face_area_and_normal_f64(&working, fid) else {
                continue;
            };

            let adj_map = build_edge_face_incidence(&working)?;
            let mut adjacent_walls: Vec<(FaceId, [f64; 3])> = Vec::new();
            let mut seen_walls = BTreeSet::new();
            let mut walls_convex = true;
            for i in 0..outer_verts.len() {
                let a = outer_verts[i];
                let b = outer_verts[(i + 1) % outer_verts.len()];
                let Some(adj) = adj_map.get(&edge_key([a, b])) else {
                    walls_convex = false;
                    break;
                };
                if adj.len() != 2 {
                    walls_convex = false;
                    break;
                }
                let other_fid = if adj[0] == fid { adj[1] } else { adj[0] };
                let Ok((_, n_other)) = face_area_and_normal_f64(&working, other_fid) else {
                    walls_convex = false;
                    break;
                };
                let Some(outward) = outer_edge_outward(&working, a, b, n_face) else {
                    walls_convex = false;
                    break;
                };
                if dot_f64(n_other, outward) <= 0.0 {
                    walls_convex = false;
                    break;
                }
                if seen_walls.insert(other_fid) {
                    adjacent_walls.push((other_fid, n_other));
                }
            }
            if !walls_convex {
                continue;
            }

            let Some(bbox_before) = mesh_aabb_f64(&working) else {
                continue;
            };

            let policy = if has_holes {
                RegionAttributePolicy::GeneratedChartsOuterOnly
            } else {
                RegionAttributePolicy::GeneratedCharts
            };
            let mut inset_candidates = vec![Operation::InsetRegion {
                faces: vec![fid],
                distance: width,
                attribute_policy: policy,
            }];
            if !has_holes {
                inset_candidates.push(Operation::Inset {
                    face: fid,
                    distance: width,
                });
            }

            let mut step_a = None;
            for op in inset_candidates {
                if let Ok((_, next_mesh)) = mesh_model::plan_and_evaluate(&working, &op) {
                    step_a = Some((op, next_mesh));
                    break;
                }
            }
            let Some((inset_op, after_inset)) = step_a else {
                continue;
            };

            let offset = to_f32_vec3(
                [
                    -n_face[0] * f64::from(width),
                    -n_face[1] * f64::from(width),
                    -n_face[2] * f64::from(width),
                ],
                "planar cap chamfer offset",
            )?;
            let transform_op = Operation::Transform {
                vertices: outer_verts.clone(),
                matrix: IDENTITY_F32,
                offset,
            };
            let Ok((_, after_transform)) =
                mesh_model::plan_and_evaluate(&after_inset, &transform_op)
            else {
                continue;
            };

            let Some(bbox_after) = mesh_aabb_f64(&after_transform) else {
                continue;
            };
            let bbox_preserved = (0..3).all(|k| {
                bbox_after.0[k] >= bbox_before.0[k] - 1e-4
                    && bbox_after.1[k] <= bbox_before.1[k] + 1e-4
            });
            if !bbox_preserved {
                continue;
            }
            let walls_preserved = adjacent_walls.iter().all(|&(wfid, old_n)| {
                face_area_and_normal_f64(&after_transform, wfid)
                    .is_ok_and(|(_, new_n)| dot_f64(old_n, new_n) > 0.99)
            });
            if !walls_preserved {
                continue;
            }

            working = after_transform;
            used_outer_verts.extend(outer_verts);
            commands.push(Command::Operation {
                operation: inset_op,
                output_prefix: None,
            });
            commands.push(Command::Operation {
                operation: transform_op,
                output_prefix: None,
            });
        }

        if commands.is_empty() {
            return Err(MoldError::InvalidArgument(
                "chamfer_outer_caps could not chamfer any horizontal outer cap at the given width"
                    .into(),
            ));
        }

        self.commit_commands("chamfer_outer_caps", commands)?;
        Ok(self)
    }

    /// Execute an exact rational solid Boolean (`Union`, `Difference`, or `Intersection`)
    /// against `operand`.
    ///
    /// Automatically triangulates declared quad faces (`quad_diagonal.is_some()`) on both
    /// `self` and `operand` in batches of 256 prior to `BooleanSolid`.
    pub fn boolean(mut self, kind: BooleanKind, operand: &Model) -> Result<Self> {
        if self.mesh().faces.is_empty() {
            return Err(MoldError::InvalidArgument(
                "boolean requires a non-empty target mesh".into(),
            ));
        }
        if operand.mesh().faces.is_empty() {
            return Err(MoldError::InvalidArgument(
                "boolean requires a non-empty operand mesh".into(),
            ));
        }

        let mut operand_mesh = operand.mesh().clone();
        let operand_quads: Vec<FaceId> = operand_mesh
            .faces
            .iter()
            .filter_map(|(&fid, face)| face.quad_diagonal.is_some().then_some(fid))
            .collect();
        for chunk in operand_quads.chunks(MAX_TRIANGULATE_FACES_BATCH) {
            let (_, next) = mesh_model::plan_and_evaluate(
                &operand_mesh,
                &Operation::TriangulateFaces {
                    faces: chunk.to_vec(),
                },
            )?;
            operand_mesh = next;
        }
        mesh_model::spatial::remember_validated_mesh(&operand_mesh);

        let self_quads: Vec<FaceId> = self
            .mesh()
            .faces
            .iter()
            .filter_map(|(&fid, face)| face.quad_diagonal.is_some().then_some(fid))
            .collect();
        let mut commands =
            Vec::with_capacity(self_quads.len().div_ceil(MAX_TRIANGULATE_FACES_BATCH) + 1);
        for chunk in self_quads.chunks(MAX_TRIANGULATE_FACES_BATCH) {
            commands.push(Command::Operation {
                operation: Operation::TriangulateFaces {
                    faces: chunk.to_vec(),
                },
                output_prefix: None,
            });
        }
        commands.push(Command::Operation {
            operation: Operation::BooleanSolid {
                kind,
                operand: Box::new(operand_mesh),
                operand_roles: BTreeMap::new(),
            },
            output_prefix: None,
        });

        self.commit_commands("boolean", commands)?;
        Ok(self)
    }

    /// Convenience wrapper for [`Model::boolean`] with [`BooleanKind::Union`].
    pub fn boolean_union(self, operand: &Model) -> Result<Self> {
        self.boolean(BooleanKind::Union, operand)
    }

    /// Convenience wrapper for [`Model::boolean`] with [`BooleanKind::Difference`].
    pub fn boolean_diff(self, operand: &Model) -> Result<Self> {
        self.boolean(BooleanKind::Difference, operand)
    }

    /// Convenience wrapper for [`Model::boolean`] with [`BooleanKind::Intersection`].
    pub fn boolean_intersect(self, operand: &Model) -> Result<Self> {
        self.boolean(BooleanKind::Intersection, operand)
    }

    /// Taper the model along its Z extent with end-to-end scale `factor` (`0.01..=100.0`).
    ///
    /// Automatically computes the bounding-box center and Z extent and triangulates planar quads.
    pub fn taper_z(self, factor: f32) -> Result<Self> {
        if !factor.is_finite() || !(0.01..=100.0).contains(&factor) {
            return Err(MoldError::InvalidArgument(
                "taper_z factor must be finite in 0.01..=100.0".into(),
            ));
        }
        let (origin, length) = self.z_deform_frame("taper_z")?;
        self.deform(Deformation::Taper {
            origin,
            length,
            factor,
        })
    }

    /// Twist the model around the Z axis by `angle_deg` degrees (`-3600.0..=3600.0`).
    ///
    /// Automatically computes the bounding-box center and Z extent and triangulates planar quads.
    pub fn twist_z(self, angle_deg: f32) -> Result<Self> {
        if !angle_deg.is_finite() || !(-3600.0..=3600.0).contains(&angle_deg) {
            return Err(MoldError::InvalidArgument(
                "twist_z angle_deg must be finite in -3600.0..=3600.0".into(),
            ));
        }
        let (origin, length) = self.z_deform_frame("twist_z")?;
        self.deform(Deformation::Twist {
            origin,
            length,
            angle_degrees: angle_deg,
        })
    }

    /// Bend the model along the Z axis by `angle_deg` degrees (`-180.0..=180.0`).
    ///
    /// Automatically computes the bounding-box center and Z extent and triangulates planar quads.
    pub fn bend_z(self, angle_deg: f32) -> Result<Self> {
        if !angle_deg.is_finite() || !(-180.0..=180.0).contains(&angle_deg) {
            return Err(MoldError::InvalidArgument(
                "bend_z angle_deg must be finite in -180.0..=180.0".into(),
            ));
        }
        let (origin, length) = self.z_deform_frame("bend_z")?;
        self.deform(Deformation::Bend {
            origin,
            length,
            angle_degrees: angle_deg,
        })
    }

    /// Apply a kernel [`Deformation`] to all vertices, automatically triangulating planar
    /// quads/polygons without declared diagonals in the same atomic transaction.
    pub fn deform(mut self, deformation: Deformation) -> Result<Self> {
        let vertices = self.all_vertices("deform")?;
        let faces_to_triangulate: Vec<FaceId> = self
            .mesh()
            .faces
            .iter()
            .filter_map(|(&fid, face)| {
                (face.vertices.len() > 3 && face.quad_diagonal.is_none()).then_some(fid)
            })
            .collect();
        let mut commands = Vec::with_capacity(
            faces_to_triangulate
                .len()
                .div_ceil(MAX_TRIANGULATE_FACES_BATCH)
                + 1,
        );
        for chunk in faces_to_triangulate.chunks(MAX_TRIANGULATE_FACES_BATCH) {
            commands.push(Command::Operation {
                operation: Operation::TriangulateFaces {
                    faces: chunk.to_vec(),
                },
                output_prefix: None,
            });
        }
        commands.push(Command::Operation {
            operation: Operation::Deform {
                vertices,
                deformation,
            },
            output_prefix: None,
        });
        self.commit_commands("deform", commands)?;
        Ok(self)
    }

    /// Apply a sculpted brush stroke across all faces in one atomic transaction.
    ///
    /// Automatically triangulates any n-gons (`len > 4`) or holed faces in chunks of 256 prior
    /// to sculpting.
    #[allow(clippy::too_many_arguments)]
    pub fn sculpt_stroke(
        self,
        brush: SculptBrushKind,
        stroke: &[[f32; 3]],
        radius: f32,
        strength: f32,
        delta: Option<[f32; 3]>,
        falloff: SculptFalloff,
        symmetry: Option<SculptSymmetry>,
    ) -> Result<Self> {
        if stroke.is_empty() {
            return Err(MoldError::InvalidArgument(
                "sculpt_stroke requires at least one stroke point".into(),
            ));
        }
        if stroke.iter().flatten().any(|v| !v.is_finite()) {
            return Err(MoldError::InvalidArgument(
                "sculpt_stroke points must contain finite coordinates".into(),
            ));
        }
        if !radius.is_finite() || radius <= 0.0 {
            return Err(MoldError::InvalidArgument(
                "sculpt_stroke radius must be finite and positive".into(),
            ));
        }
        if !strength.is_finite() {
            return Err(MoldError::InvalidArgument(
                "sculpt_stroke strength must be finite".into(),
            ));
        }
        if let Some(d) = delta
            && d.iter().any(|v| !v.is_finite())
        {
            return Err(MoldError::InvalidArgument(
                "sculpt_stroke delta must contain finite coordinates".into(),
            ));
        }
        self.apply_sculpt_edit(
            "sculpt_stroke",
            GameEdit::SculptStroke {
                brush,
                stroke: stroke.to_vec(),
                radius,
                strength,
                delta,
                falloff,
                symmetry,
            },
        )
    }

    /// Displace the surface with deterministic procedural sculpting noise in one atomic
    /// transaction.
    ///
    /// Automatically triangulates any n-gons (`len > 4`) or holed faces in chunks of 256 prior
    /// to applying noise displacement.
    pub fn sculpt_noise(
        self,
        kind: SculptNoiseKind,
        amplitude: f32,
        frequency: f32,
        octaves: u32,
        seed: u32,
        symmetry: Option<SculptSymmetry>,
    ) -> Result<Self> {
        if !amplitude.is_finite() {
            return Err(MoldError::InvalidArgument(
                "sculpt_noise amplitude must be finite".into(),
            ));
        }
        if !frequency.is_finite() || frequency <= 0.0 {
            return Err(MoldError::InvalidArgument(
                "sculpt_noise frequency must be finite and positive".into(),
            ));
        }
        if octaves == 0 {
            return Err(MoldError::InvalidArgument(
                "sculpt_noise octaves must be at least 1".into(),
            ));
        }
        self.apply_sculpt_edit(
            "sculpt_noise",
            GameEdit::SculptNoise {
                noise_kind: kind,
                amplitude,
                frequency,
                octaves,
                lacunarity: 2.0,
                gain: 0.5,
                seed,
                symmetry,
                center: None,
                radius: None,
            },
        )
    }

    /// Elastically reshape the model using bounded As-Rigid-As-Possible (ARAP) deformation in one
    /// atomic transaction.
    ///
    /// Pins `pin_vertices`, transforms `handle_vertices` about their centroid by
    /// `handle_rotation_deg` (XYZ Euler degrees) and `handle_offset`, and automatically
    /// triangulates any planar polygons without explicit diagonals (`vertices.len() > 3 &&
    /// quad_diagonal.is_none()`) in chunks of 256 prior to solving. When `preserve_volume` is
    /// `true`, runs [`Operation::VolumeArap`] with `volume_tolerance = 1e-3`.
    pub fn reshape_arap(
        mut self,
        pin_vertices: &[VertexId],
        handle_vertices: &[VertexId],
        handle_offset: [f32; 3],
        handle_rotation_deg: [f32; 3],
        preserve_volume: bool,
    ) -> Result<Self> {
        if handle_offset.iter().any(|v| !v.is_finite()) {
            return Err(MoldError::InvalidArgument(
                "reshape_arap handle_offset must be finite".into(),
            ));
        }
        if handle_rotation_deg.iter().any(|v| !v.is_finite()) {
            return Err(MoldError::InvalidArgument(
                "reshape_arap handle_rotation_deg must be finite".into(),
            ));
        }
        if pin_vertices.is_empty() {
            return Err(MoldError::InvalidArgument(
                "reshape_arap requires at least one pin vertex".into(),
            ));
        }
        if handle_vertices.is_empty() {
            return Err(MoldError::InvalidArgument(
                "reshape_arap requires at least one handle vertex".into(),
            ));
        }
        let all_vertices = self.all_vertices("reshape_arap")?;

        let mut pin_set = BTreeSet::new();
        for &v in pin_vertices {
            if !self.mesh().vertices.contains_key(&v) {
                return Err(MoldError::InvalidArgument(format!(
                    "reshape_arap pin vertex {} does not exist",
                    v.0
                )));
            }
            if !pin_set.insert(v) {
                return Err(MoldError::InvalidArgument(format!(
                    "reshape_arap pin_vertices contains duplicate vertex {}",
                    v.0
                )));
            }
        }

        let mut handle_set = BTreeSet::new();
        let mut centroid = [0.0_f64; 3];
        for &v in handle_vertices {
            let Some(pos) = self.mesh().vertices.get(&v) else {
                return Err(MoldError::InvalidArgument(format!(
                    "reshape_arap handle vertex {} does not exist",
                    v.0
                )));
            };
            if pin_set.contains(&v) {
                return Err(MoldError::InvalidArgument(format!(
                    "reshape_arap pin_vertices and handle_vertices must be disjoint (overlap at vertex {})",
                    v.0
                )));
            }
            if !handle_set.insert(v) {
                return Err(MoldError::InvalidArgument(format!(
                    "reshape_arap handle_vertices contains duplicate vertex {}",
                    v.0
                )));
            }
            centroid[0] += f64::from(pos[0]);
            centroid[1] += f64::from(pos[1]);
            centroid[2] += f64::from(pos[2]);
        }

        let count = handle_vertices.len() as f64;
        let center = to_f32_vec3(
            [
                centroid[0] / count,
                centroid[1] / count,
                centroid[2] / count,
            ],
            "reshape_arap handle center",
        )?;
        let rot = euler_xyz_matrix_f64(handle_rotation_deg.map(f64::from));
        let matrix = to_f32_mat3(rot)?;

        let faces_to_triangulate: Vec<FaceId> = self
            .mesh()
            .faces
            .iter()
            .filter_map(|(&fid, face)| {
                (face.vertices.len() > 3 && face.quad_diagonal.is_none()).then_some(fid)
            })
            .collect();
        let mut commands = Vec::with_capacity(
            faces_to_triangulate
                .len()
                .div_ceil(MAX_TRIANGULATE_FACES_BATCH)
                + 1,
        );
        for chunk in faces_to_triangulate.chunks(MAX_TRIANGULATE_FACES_BATCH) {
            commands.push(Command::Operation {
                operation: Operation::TriangulateFaces {
                    faces: chunk.to_vec(),
                },
                output_prefix: None,
            });
        }

        let handle = ArapHandle {
            vertices: handle_vertices.to_vec(),
            center,
            matrix,
            offset: handle_offset,
        };
        let arap_op = if preserve_volume {
            Operation::VolumeArap {
                vertices: all_vertices.clone(),
                pins: pin_vertices.to_vec(),
                handles: vec![handle],
                params: ArapVolumeParams {
                    iterations: 64,
                    tolerance: 1e-4,
                    volume_tolerance: 1e-3,
                    components: vec![all_vertices],
                },
            }
        } else {
            Operation::ArapDeform {
                vertices: all_vertices,
                pins: pin_vertices.to_vec(),
                handles: vec![handle],
                params: ArapParams {
                    iterations: 64,
                    tolerance: 1e-4,
                },
            }
        };
        commands.push(Command::Operation {
            operation: arap_op,
            output_prefix: None,
        });
        self.commit_commands("reshape_arap", commands)?;
        Ok(self)
    }

    /// Run `levels` (`1..=4`) Catmull-Clark subdivision passes over all faces in one atomic transaction.
    pub fn subdivide(mut self, levels: u32) -> Result<Self> {
        if !(1..=4).contains(&levels) {
            return Err(MoldError::InvalidArgument(
                "subdivide levels must be in 1..=4".into(),
            ));
        }
        let all_faces = self.all_faces("subdivide")?;
        self.commit_operation(
            "subdivide",
            Operation::Game(GameOperation::Edit {
                faces: all_faces,
                edit: GameEdit::SubdivideLevels { levels },
            }),
        )?;
        Ok(self)
    }

    /// Slice the solid with the plane `(origin, normal)`, keeping `side` and capping the cut.
    pub fn plane_cut(mut self, origin: [f32; 3], normal: [f32; 3], side: CutSide) -> Result<Self> {
        if origin.iter().any(|v| !v.is_finite()) {
            return Err(MoldError::InvalidArgument(
                "plane_cut origin must be finite".into(),
            ));
        }
        let unit_n = normalize_f64(normal.map(f64::from), "plane_cut normal")?;
        let normal_f32 = if normal == [0.0, 0.0, 0.0] {
            to_f32_vec3(unit_n, "plane_cut normal")?
        } else {
            normal
        };
        if self.mesh().faces.is_empty() {
            return Err(MoldError::InvalidArgument(
                "plane_cut requires a non-empty mesh".into(),
            ));
        }

        let quad_faces: Vec<FaceId> = self
            .mesh()
            .faces
            .iter()
            .filter_map(|(&fid, face)| face.quad_diagonal.is_some().then_some(fid))
            .collect();
        let mut commands =
            Vec::with_capacity(quad_faces.len().div_ceil(MAX_TRIANGULATE_FACES_BATCH) + 1);
        for chunk in quad_faces.chunks(MAX_TRIANGULATE_FACES_BATCH) {
            commands.push(Command::Operation {
                operation: Operation::TriangulateFaces {
                    faces: chunk.to_vec(),
                },
                output_prefix: None,
            });
        }
        commands.push(Command::Operation {
            operation: Operation::PlaneCut {
                origin,
                normal: normal_f32,
                keep: side,
                cap: true,
                cap_material: 0,
                separation: 0.0,
            },
            output_prefix: None,
        });
        self.commit_commands("plane_cut", commands)?;
        Ok(self)
    }

    /// Generate a mitered strip (such as a road or path) clipped against upward-facing terrain
    /// triangles (`nz > 0.1`).
    pub fn terrain_strip(mut self, params: TerrainStripParams) -> Result<Self> {
        let faces = self.upward_terrain_faces("terrain_strip")?;
        self.commit_operation("terrain_strip", Operation::TerrainStrip { faces, params })?;
        Ok(self)
    }

    /// Grade an exact-cut bounded pad with a smooth transition boundary into upward-facing
    /// terrain triangles (`nz > 0.1`).
    pub fn terrain_grade(mut self, params: TerrainGradeParams) -> Result<Self> {
        let faces = self.upward_terrain_faces("terrain_grade")?;
        self.commit_operation("terrain_grade", Operation::TerrainGrade { faces, params })?;
        Ok(self)
    }

    /// Generate a closed footprint foundation solid over clipped upward-facing terrain
    /// triangles (`nz > 0.1`).
    pub fn terrain_footprint(mut self, params: TerrainFootprintParams) -> Result<Self> {
        let faces = self.upward_terrain_faces("terrain_footprint")?;
        self.commit_operation(
            "terrain_footprint",
            Operation::TerrainFootprint { faces, params },
        )?;
        Ok(self)
    }

    /// Carve a smooth road, sunken river channel, or flat plateau pad along an XY polyline on
    /// this terrain/heightfield mesh, optionally painting terrain-splat `COLOR_0` vertex colors,
    /// and commit atomically with full undo/redo support.
    pub fn carve_terrain_path_with_report(
        &mut self,
        options: &CarvePathOptions,
    ) -> Result<CarvePathStats> {
        if self.mesh().faces.is_empty() || self.mesh().vertices.is_empty() {
            return Err(MoldError::InvalidArgument(
                "carve_terrain_path requires a non-empty terrain mesh".into(),
            ));
        }
        let report = carve_heightfield_path(self.mesh(), options)?;
        self.commit_operation(
            "carve_terrain_path",
            Operation::Game(GameOperation::LoadMesh {
                mesh: Box::new(report.mesh),
                replace: true,
                allow_self_intersections: false,
            }),
        )?;
        Ok(report.stats)
    }

    /// Carve a smooth road, sunken river channel, or flat plateau pad along an XY polyline on
    /// this terrain/heightfield mesh, committing atomically with full undo/redo support.
    pub fn carve_terrain_path(&mut self, options: &CarvePathOptions) -> Result<&mut Self> {
        let _stats = self.carve_terrain_path_with_report(options)?;
        Ok(self)
    }

    /// Apply angle-based auto-smoothing across all faces in one atomic transaction.
    ///
    /// Sets smooth shading on faces with smooth neighbors and marks edges whose dihedral angle
    /// exceeds `angle_deg` as sharp (`crease = 1.0`) while softening edges within the threshold
    /// (`crease = 0.0`), preserving each edge's existing UV `seam` flag.
    pub fn auto_smooth(mut self, angle_deg: f32) -> Result<Self> {
        let all_faces = self.all_faces("auto_smooth")?;
        let plan = auto_smooth_edges(self.mesh(), &all_faces, angle_deg)?;

        let mut commands = Vec::with_capacity(5);
        if !plan.smooth_faces.is_empty() {
            commands.push(Command::Operation {
                operation: Operation::SetFaceShading {
                    faces: plan.smooth_faces,
                    shading: FaceShading::Smooth,
                },
                output_prefix: None,
            });
        }

        let mesh = self.mesh();
        let mut sharp_seamed = Vec::new();
        let mut sharp_unseamed = Vec::new();
        for eid in plan.sharp_edges {
            if mesh.edges.get(&eid).is_some_and(|e| e.seam) {
                sharp_seamed.push(eid);
            } else {
                sharp_unseamed.push(eid);
            }
        }

        let mut soft_seamed = Vec::new();
        let mut soft_unseamed = Vec::new();
        for eid in plan.soft_edges {
            if mesh.edges.get(&eid).is_some_and(|e| e.seam) {
                soft_seamed.push(eid);
            } else {
                soft_unseamed.push(eid);
            }
        }

        for (edges, seam, crease) in [
            (sharp_seamed, true, 1.0_f32),
            (sharp_unseamed, false, 1.0_f32),
            (soft_seamed, true, 0.0_f32),
            (soft_unseamed, false, 0.0_f32),
        ] {
            if !edges.is_empty() {
                commands.push(Command::Operation {
                    operation: Operation::SetEdgeAttributes {
                        edges,
                        seam,
                        crease,
                    },
                    output_prefix: None,
                });
            }
        }

        if !commands.is_empty() {
            let req_id = self.next_request_id("auto_smooth");
            let mut exec = ReferenceExecutor;
            self.document.apply_commands(req_id, commands, &mut exec)?;
            self.lods.clear();
            self.baked_maps = None;
            self.embedded_textures.clear();
            self.rebind_skin_if_present();
        }
        Ok(self)
    }

    /// Atomically apply an arbitrary kernel [`Operation`] to this model in place.
    ///
    /// On error, the model remains completely unchanged at its previous revision.
    pub fn apply_operation(&mut self, operation: Operation) -> Result<()> {
        self.commit_operation("apply_operation", operation)
    }

    /// Atomically apply an arbitrary batch of [`Command`]s to this model in place.
    ///
    /// On error, the model remains completely unchanged at its previous revision.
    pub fn apply_commands(&mut self, commands: Vec<Command>) -> Result<()> {
        self.commit_commands("apply_commands", commands)
    }

    /// Select logical faces whose outward normal dot-product with `normal` is at least `min_dot`.
    pub fn select_faces_by_normal(&self, normal: [f32; 3], min_dot: f32) -> Result<Vec<FaceId>> {
        Ok(mesh_model::select_faces_by_normal(
            self.mesh(),
            normal.map(f64::from),
            f64::from(min_dot),
        )?)
    }

    /// Register a named PBR material and assign it to every face of the model.
    pub fn assign_material_all(self, name: &str, material: PbrMaterial) -> Result<Self> {
        let faces = self.all_faces("assign_material_all")?;
        self.assign_material_inner(name, faces, material, true)
    }

    /// Register a named PBR material and assign it to the specified `faces`.
    pub fn assign_material_faces(
        self,
        name: &str,
        faces: &[FaceId],
        material: PbrMaterial,
    ) -> Result<Self> {
        if faces.is_empty() {
            return Err(MoldError::InvalidArgument(
                "assign_material_faces requires at least one face".into(),
            ));
        }
        let unique: BTreeSet<FaceId> = faces.iter().copied().collect();
        let targeting_all =
            !self.mesh().faces.is_empty() && unique.len() == self.mesh().faces.len();
        self.assign_material_inner(name, faces.to_vec(), material, targeting_all)
    }

    /// Register a named PBR material and assign it to all faces aligned with `normal` (`>= min_dot`).
    pub fn assign_material_by_normal(
        self,
        name: &str,
        normal: [f32; 3],
        min_dot: f32,
        material: PbrMaterial,
    ) -> Result<Self> {
        let faces = self.select_faces_by_normal(normal, min_dot)?;
        if faces.is_empty() {
            return Err(MoldError::InvalidArgument(
                "assign_material_by_normal matched zero faces".into(),
            ));
        }
        self.assign_material_faces(name, &faces, material)
    }

    /// Run deterministic angle-based smart UV unwrapping and skyline-shelf packing into `[0, 1]^2`.
    pub fn smart_uv_unwrap(mut self, options: SmartUvOptions) -> Result<Self> {
        let faces = self.all_faces("smart_uv_unwrap")?;
        let op = Operation::Game(GameOperation::Edit {
            faces: faces.clone(),
            edit: GameEdit::SmartUnwrapPack {
                angle_limit_deg: options.angle_limit_deg,
                margin: options.margin,
                texel_density: options.texel_density,
                texture_size: options.texture_size,
            },
        });
        let req_id = self.next_request_id("smart_uv_unwrap");
        let mut exec = ReferenceExecutor;
        self.document.apply(req_id, vec![op], &mut exec)?;
        let report = inspect_smart_uv_report(self.mesh(), &faces, options.texture_size);
        self.last_uv_report = Some(report);
        self.lods.clear();
        self.baked_maps = None;
        self.embedded_textures.clear();
        self.rebind_skin_if_present();
        Ok(self)
    }

    /// Bake procedural linear RGBA vertex colors (`COLOR_0`) onto every face corner of this
    /// model, committing atomically with full undo/redo support while preserving registered PBR
    /// materials and embedded textures.
    pub fn bake_vertex_colors_with_report(
        &mut self,
        options: &VertexColorOptions,
    ) -> Result<VertexColorStats> {
        if self.mesh().faces.is_empty() || self.mesh().vertices.is_empty() {
            return Err(MoldError::InvalidArgument(
                "bake_vertex_colors requires a non-empty mesh".into(),
            ));
        }
        let report = bake_vertex_colors(self.mesh(), options)?;
        let req_id = self.next_request_id("bake_vertex_colors");
        let mut exec = ReferenceExecutor;
        self.document.apply(
            req_id,
            vec![Operation::Game(GameOperation::LoadMesh {
                mesh: Box::new(report.mesh),
                replace: true,
                allow_self_intersections: false,
            })],
            &mut exec,
        )?;
        self.lods.clear();
        self.rebind_skin_if_present();
        Ok(report.stats)
    }

    /// Bake procedural linear RGBA vertex colors (`COLOR_0`) onto every face corner of this
    /// model, committing atomically with full undo/redo support while preserving registered PBR
    /// materials and embedded textures.
    pub fn bake_vertex_colors(&mut self, options: &VertexColorOptions) -> Result<&mut Self> {
        let _stats = self.bake_vertex_colors_with_report(options)?;
        Ok(self)
    }

    /// Bake procedural UV-space PBR textures (ambient occlusion, curvature, tangent-space normal)
    /// into PNG bytes, attach the generated AO and normal maps to registered materials, and store
    /// them for automatic GLB embedding.
    pub fn bake_pbr_maps(mut self, options: BakeOptions) -> Result<Self> {
        if self.mesh().faces.is_empty() || self.mesh().vertices.is_empty() {
            return Err(MoldError::InvalidArgument(
                "bake_pbr_maps requires a non-empty mesh".into(),
            ));
        }
        let maps = bake_procedural_maps(self.mesh(), &options)?;
        self.store_baked_maps(maps);
        Ok(self)
    }

    /// Bake high-poly geometric detail (ambient occlusion, curvature, tangent-space normal) onto
    /// this low-poly model's UV0 space, attach the generated AO and normal maps to registered
    /// materials, and store them for automatic GLB embedding.
    pub fn bake_from_high_poly(
        mut self,
        high_poly: &Model,
        options: HighToLowBakeOptions,
    ) -> Result<Self> {
        if self.mesh().faces.is_empty() || self.mesh().vertices.is_empty() {
            return Err(MoldError::InvalidArgument(
                "bake_from_high_poly requires a non-empty low-poly mesh".into(),
            ));
        }
        if high_poly.mesh().faces.is_empty() || high_poly.mesh().vertices.is_empty() {
            return Err(MoldError::InvalidArgument(
                "bake_from_high_poly requires a non-empty high-poly mesh".into(),
            ));
        }
        let maps = bake_high_to_low(self.mesh(), high_poly.mesh(), &options)?;
        self.store_baked_maps(maps);
        Ok(self)
    }

    /// Evaluate a composable procedural [`MaterialGraph`] DAG onto this model's UV0 space,
    /// returning both PNG-encoded and raw RGB/grayscale buffers ready for glTF 2.0 or KTX2.
    pub fn evaluate_material_graph(
        &self,
        graph: &MaterialGraph,
        options: &MaterialGraphOptions,
    ) -> Result<MaterialGraphMaps> {
        if self.mesh().faces.is_empty() || self.mesh().vertices.is_empty() {
            return Err(MoldError::InvalidArgument(
                "evaluate_material_graph requires a non-empty mesh".into(),
            ));
        }
        Ok(kernel_evaluate_material_graph(self.mesh(), graph, options)?)
    }

    /// Studio-grade high-poly to low-poly texture baker supporting up to 4K (`4096px`), 2×2 SSAA,
    /// dirty/non-manifold high-poly soups, and full map sets (normal, AO, curvature, height,
    /// thickness/SSS, bent normal, color-ID, and high→low PBR transfer).
    pub fn bake_extended_maps(
        &self,
        high_poly: HighPolySource<'_>,
        high_poly_materials: Option<&BTreeMap<u32, Material>>,
        options: &ExtendedBakeOptions,
    ) -> Result<ExtendedBakedMaps> {
        if self.mesh().faces.is_empty() || self.mesh().vertices.is_empty() {
            return Err(MoldError::InvalidArgument(
                "bake_extended_maps requires a non-empty low-poly mesh".into(),
            ));
        }
        Ok(kernel_bake_extended_maps(
            self.mesh(),
            high_poly,
            high_poly_materials,
            options,
        )?)
    }

    /// Bake this model into a flat SAH-built static [`mold_runtime::TrimeshBvh`] physics collider.
    pub fn bake_trimesh_bvh(&self) -> Result<mold_runtime::TrimeshBvh> {
        if self.mesh().faces.is_empty() || self.mesh().vertices.is_empty() {
            return Err(MoldError::InvalidArgument(
                "bake_trimesh_bvh requires a non-empty mesh".into(),
            ));
        }
        Ok(kernel_bake_trimesh_bvh(self.mesh())?)
    }

    /// Bake this Z-up model into a Recast-style convex-polygon runtime [`mold_runtime::NavMesh`].
    pub fn bake_navmesh(&self, options: &NavMeshBakeOptions) -> Result<mold_runtime::NavMesh> {
        if self.mesh().faces.is_empty() || self.mesh().vertices.is_empty() {
            return Err(MoldError::InvalidArgument(
                "bake_navmesh requires a non-empty mesh".into(),
            ));
        }
        Ok(kernel_bake_navmesh(self.mesh(), options)?)
    }

    /// Synthesize a complete procedural PBR texture set (albedo, metallic-roughness, tangent-space
    /// normal, and ambient occlusion) from a [`crate::MaterialPreset`], attach the generated maps
    /// to the named material slot, and embed the PNGs for automatic GLB export.
    ///
    /// If all UV0 coordinates on the mesh are `[0.0, 0.0]`, automatically runs
    /// [`Model::smart_uv_unwrap`] (`angle_limit_deg = 45.0`, `margin = 0.02`) before synthesis.
    pub fn synthesize_material(
        mut self,
        material_name: impl Into<String>,
        options: MaterialSynthOptions,
    ) -> Result<Self> {
        if self.mesh().faces.is_empty() || self.mesh().vertices.is_empty() {
            return Err(MoldError::InvalidArgument(
                "synthesize_material requires a non-empty mesh".into(),
            ));
        }
        let raw_name = material_name.into();
        let clean_name = raw_name.trim();
        if clean_name.is_empty()
            || clean_name.len() > 256
            || clean_name.chars().any(char::is_control)
        {
            return Err(MoldError::InvalidArgument(
                "material name must be non-empty, <= 256 bytes, and contain no control characters"
                    .into(),
            ));
        }

        let has_uvs = self
            .mesh()
            .faces
            .values()
            .flat_map(|f| f.corner_uvs.iter())
            .any(|uv| uv[0].abs() > 0.0 || uv[1].abs() > 0.0);
        if !has_uvs {
            self = self.smart_uv_unwrap(SmartUvOptions {
                angle_limit_deg: 45.0,
                margin: 0.02,
                ..SmartUvOptions::default()
            })?;
        }

        let maps = synthesize_pbr_material(self.mesh(), &options)?;

        let slot = if let Some(&existing) = self.material_names.get(clean_name) {
            existing
        } else if self.materials.is_empty() {
            if self.mesh().faces.values().any(|f| f.material != 0) {
                let all_faces = self.all_faces("synthesize_material")?;
                let req_id = self.next_request_id("synthesize_material");
                let mut exec = ReferenceExecutor;
                self.document.apply(
                    req_id,
                    vec![Operation::SetMaterial {
                        faces: all_faces,
                        material: 0,
                    }],
                    &mut exec,
                )?;
                self.lods.clear();
                self.rebind_skin_if_present();
            }
            0
        } else if self.mesh().faces.values().any(|f| f.material == 0) {
            0
        } else {
            self.mesh()
                .faces
                .values()
                .map(|f| f.material)
                .min()
                .unwrap_or(0)
        };

        self.material_names
            .retain(|k, v| *v != slot || k == clean_name);
        self.material_names.insert(clean_name.to_owned(), slot);
        let mat = self.materials.entry(slot).or_insert_with(|| Material {
            name: Some(clean_name.to_owned()),
            ..Default::default()
        });
        mat.name = Some(clean_name.to_owned());

        let sanitized_prefix = sanitize_texture_prefix(clean_name);
        apply_synthesized_maps_to_material(
            mat,
            &sanitized_prefix,
            &maps,
            &mut self.embedded_textures,
        );
        self.prune_unused_embedded_textures();
        Ok(self)
    }

    /// Synthesize a multi-zone 3D-space and `$role`-driven procedural PBR character texture set
    /// (albedo, metallic-roughness, OpenGL tangent-space normal, and ambient occlusion PNGs) into
    /// a single-draw-call material at slot `0` and embed all 4 PNGs on this model.
    ///
    /// Automatically runs smart UV unwrapping (`angle_limit_deg = 45.0`, `margin = 0.02`) when
    /// UV0 is missing, inherits semantic face roles registered on this model when
    /// `spec.role_faces` is empty, and preserves any attached skeletal rig via non-invalidating
    /// skin rebinding.
    pub fn synthesize_character_pbr(
        &mut self,
        spec: &CharacterPaintSpec,
    ) -> Result<CharacterPaintResult> {
        if self.mesh().faces.is_empty() || self.mesh().vertices.is_empty() {
            return Err(MoldError::InvalidArgument(
                "synthesize_character_pbr requires a non-empty mesh".into(),
            ));
        }

        let has_uvs = self
            .mesh()
            .faces
            .values()
            .flat_map(|f| f.corner_uvs.iter())
            .any(|uv| uv[0].abs() > 0.0 || uv[1].abs() > 0.0);
        if !has_uvs {
            let faces = self.all_faces("synthesize_character_pbr")?;
            let texture_size = spec.resolution.clamp(32, 1024);
            let op = Operation::Game(GameOperation::Edit {
                faces: faces.clone(),
                edit: GameEdit::SmartUnwrapPack {
                    angle_limit_deg: 45.0,
                    margin: 0.02,
                    texel_density: None,
                    texture_size,
                },
            });
            let req_id = self.next_request_id("synthesize_character_pbr_uv");
            let mut exec = ReferenceExecutor;
            self.document.apply(req_id, vec![op], &mut exec)?;
            let report = inspect_smart_uv_report(self.mesh(), &faces, texture_size);
            self.last_uv_report = Some(report);
            self.lods.clear();
            self.baked_maps = None;
            self.embedded_textures.clear();
            self.rebind_skin_if_present();
        }

        let mut effective_spec = spec.clone();
        if effective_spec.role_faces.is_empty() {
            for (name, selection) in &self.document.content().selections {
                let faces: Vec<FaceId> = selection
                    .entities
                    .iter()
                    .filter_map(|e| match *e {
                        EntityRef::Face(fid) => Some(fid),
                        _ => None,
                    })
                    .collect();
                if !faces.is_empty() {
                    effective_spec.role_faces.insert(name.clone(), faces);
                }
            }
        }

        let result = synthesize_character_pbr(self.mesh(), &effective_spec)?;

        if self.mesh().faces.values().any(|f| f.material != 0) {
            let all_faces = self.all_faces("synthesize_character_pbr")?;
            let req_id = self.next_request_id("synthesize_character_pbr_mat");
            let mut exec = ReferenceExecutor;
            self.document.apply(
                req_id,
                vec![Operation::SetMaterial {
                    faces: all_faces,
                    material: 0,
                }],
                &mut exec,
            )?;
            self.lods.clear();
            self.rebind_skin_if_present();
        }

        let mat_name = result
            .material
            .name
            .clone()
            .unwrap_or_else(|| "character_pbr".to_owned());
        self.material_names.retain(|k, v| *v != 0 || k == &mat_name);
        self.material_names.insert(mat_name, 0);
        self.materials.insert(0, result.material.clone());
        for (uri, png_bytes) in &result.embedded_textures {
            self.embedded_textures
                .insert(uri.clone(), png_bytes.clone());
        }
        self.prune_unused_embedded_textures();
        self.lods.clear();
        Ok(result)
    }

    /// Synthesize procedural UV-space PBR texture maps (albedo, metallic-roughness, tangent-space
    /// normal, and ambient occlusion) without mutating this model, returning the raw PNG buffers
    /// and summary statistics.
    pub fn synthesize_material_maps(
        &self,
        options: &MaterialSynthOptions,
    ) -> Result<SynthesizedMaterialMaps> {
        if self.mesh().faces.is_empty() || self.mesh().vertices.is_empty() {
            return Err(MoldError::InvalidArgument(
                "synthesize_material_maps requires a non-empty mesh".into(),
            ));
        }
        Ok(synthesize_pbr_material(self.mesh(), options)?)
    }

    /// Generate a decreasing chain of simplified LOD meshes (`LOD1..LODn`) using `method`.
    ///
    /// Automatically falls back to seam-relaxed simplification + `smart_unwrap_and_pack` on
    /// UV-seamed hard-surface meshes when strict seam-pinning prevents reaching a target ratio,
    /// while preserving material slot boundaries.
    pub fn generate_lods(mut self, ratios: &[f32], method: LodMethod) -> Result<Self> {
        let source = self.mesh();
        if source.faces.is_empty() || source.vertices.is_empty() {
            return Err(MoldError::InvalidArgument(
                "generate_lods requires a non-empty mesh".into(),
            ));
        }
        if !(1..=8).contains(&ratios.len()) {
            return Err(MoldError::InvalidArgument(format!(
                "generate_lods requires 1..=8 ratios (got {})",
                ratios.len()
            )));
        }
        for &r in ratios {
            if !r.is_finite() || r <= 0.05 || r >= 0.99 {
                return Err(MoldError::InvalidArgument(format!(
                    "generate_lods ratios must be finite in (0.05, 0.99) (got {r})"
                )));
            }
        }
        if ratios.windows(2).any(|w| w[1] >= w[0]) {
            return Err(MoldError::InvalidArgument(
                "generate_lods ratios must be strictly decreasing".into(),
            ));
        }

        let source_triangles = mesh_model::triangulate(source)?.mesh.triangles.len();
        if source_triangles == 0 {
            return Err(MoldError::InvalidArgument(
                "generate_lods requires at least 1 triangle".into(),
            ));
        }

        let max_target = source_triangles.saturating_sub(1).max(4);
        let mut targets = Vec::with_capacity(ratios.len());
        for &r in ratios {
            let raw = ((source_triangles as f64) * f64::from(r)).round() as usize;
            let clamped = raw.clamp(4, max_target);
            match targets.last().copied() {
                Some(prev) if clamped >= prev => {
                    if prev > 4 {
                        targets.push(prev - 1);
                    }
                }
                _ => targets.push(clamped),
            }
        }
        if targets.is_empty() {
            targets.push(source_triangles.clamp(1, 4));
        }

        let default_diag = mesh_aabb_f64(source).map_or(1.0, |(lo, hi)| {
            let dx = hi[0] - lo[0];
            let dy = hi[1] - lo[1];
            let dz = hi[2] - lo[2];
            (dx * dx + dy * dy + dz * dz).sqrt().max(1.0)
        });
        let simplify_max_error = default_diag as f32;

        let lod_options = LodOptions {
            method,
            attribute_weight: 1.0,
            ..LodOptions::default()
        };

        let mut quality_lods =
            lod_chain_with_options(source, &targets, simplify_max_error, &lod_options)?;
        let mut uv_reunwrapped = vec![false; quality_lods.len()];

        if quality_lods.iter().any(|q| !q.lod.target_reached) {
            let relaxed_src = seam_relaxed_lod_source(source);
            if let Ok(relaxed_lods) =
                lod_chain_with_options(&relaxed_src, &targets, simplify_max_error, &lod_options)
            {
                for ((strict, relaxed), flag) in quality_lods
                    .iter_mut()
                    .zip(relaxed_lods)
                    .zip(uv_reunwrapped.iter_mut())
                {
                    if !strict.lod.target_reached
                        && relaxed.lod.actual_triangles < strict.lod.actual_triangles
                    {
                        *strict = relaxed;
                        *flag = true;
                    }
                }
            }
        }

        for (qlod, &needs_uv) in quality_lods.iter_mut().zip(uv_reunwrapped.iter()) {
            if needs_uv || has_degenerate_uv0(&qlod.lod.mesh) {
                ensure_valid_lod_uvs(&mut qlod.lod.mesh);
            }
        }

        let assessments = assess_lods(source, &quality_lods, &LodAssessmentOptions::default())?;
        let mut stored = Vec::with_capacity(quality_lods.len());
        for (idx, (qlod, assessment)) in quality_lods.into_iter().zip(assessments).enumerate() {
            let max_distance_error = assessment
                .quality
                .reference
                .as_ref()
                .map_or(qlod.max_cluster_error, |r| r.maximum_sampled_distance);
            let max_normal_error_deg = assessment
                .quality
                .reference
                .as_ref()
                .map_or(0.0, |r| r.maximum_sampled_normal_deviation_degrees);
            stored.push(ModelLod {
                level: idx + 1,
                mesh: qlod.lod.mesh,
                max_distance_error: max_distance_error as f32,
                max_normal_error_deg: max_normal_error_deg as f32,
            });
        }

        self.lods = stored;
        Ok(self)
    }

    /// Fit watertight convex physics collision proxy geometry to the model.
    pub fn fit_collision(
        mut self,
        mode: AutoCollisionMode,
        max_parts: usize,
        max_hull_vertices: usize,
        name_prefix: &str,
    ) -> Result<Self> {
        if self.mesh().faces.is_empty() || self.mesh().vertices.is_empty() {
            return Err(MoldError::InvalidArgument(
                "fit_collision requires a non-empty mesh".into(),
            ));
        }
        let fitted = fit_collision(
            self.mesh(),
            mode,
            max_parts,
            max_hull_vertices,
            0.01,
            name_prefix,
        )?;
        self.colliders = fitted
            .parts
            .into_iter()
            .map(|part| ModelCollider {
                name: part.name,
                kind: part.kind,
                mesh: part.mesh,
            })
            .collect();
        self.last_containment = Some(fitted.containment_ratio);
        Ok(self)
    }

    /// Repair, offset, or hollow the active mesh via Voxel Mesh-to-SDF Shrinkwrap & Marching
    /// Tetrahedra, replacing the active geometry transactionally.
    pub fn voxel_remesh(&mut self, options: &VoxelRemeshOptions) -> Result<VoxelRemeshResult> {
        if self.mesh().faces.is_empty() || self.mesh().vertices.is_empty() {
            return Err(MoldError::InvalidArgument(
                "voxel_remesh requires a non-empty mesh".into(),
            ));
        }
        let result = voxel_remesh_mesh(self.mesh(), options)?;
        self.commit_operation(
            "voxel_remesh",
            Operation::Game(GameOperation::LoadMesh {
                mesh: Box::new(result.mesh.clone()),
                replace: true,
                allow_self_intersections: false,
            }),
        )?;
        Ok(result)
    }

    /// Hollow a closed solid strictly inward with wall thickness `thickness` at voxel grid
    /// resolution `resolution`, preserving the outer surface while creating a watertight cavity.
    pub fn shell_closed_solid(
        &mut self,
        thickness: f32,
        resolution: u32,
    ) -> Result<VoxelRemeshResult> {
        if self.mesh().faces.is_empty() || self.mesh().vertices.is_empty() {
            return Err(MoldError::InvalidArgument(
                "shell_closed_solid requires a non-empty mesh".into(),
            ));
        }
        let result = shell_closed_solid(self.mesh(), thickness, resolution as usize)?;
        self.commit_operation(
            "shell_closed_solid",
            Operation::Game(GameOperation::LoadMesh {
                mesh: Box::new(result.mesh.clone()),
                replace: true,
                allow_self_intersections: false,
            }),
        )?;
        Ok(result)
    }

    /// Decompose the active mesh into clipped-mesh volumetric VHACD convex hulls and append them
    /// to `self.colliders`, returning the number of appended hulls.
    pub fn vhacd_colliders(&mut self, options: &VhacdOptions) -> Result<usize> {
        if self.mesh().faces.is_empty() || self.mesh().vertices.is_empty() {
            return Err(MoldError::InvalidArgument(
                "vhacd_colliders requires a non-empty mesh".into(),
            ));
        }
        let parts = decompose_convex_vhacd(self.mesh(), options)?;
        let count = parts.len();
        self.colliders
            .extend(parts.into_iter().map(|part| ModelCollider {
                name: part.name,
                kind: part.kind,
                mesh: part.mesh,
            }));
        Ok(count)
    }

    /// Bevel `edges` using Mold's specialized exact bevel planners with automatic safe width
    /// clamping and general-topology fallback for valence-4+, holed, or Boolean seam edges.
    pub fn general_bevel(
        &mut self,
        edges: &[EdgeId],
        width: f32,
        segments: u32,
        auto_clamp: bool,
    ) -> Result<GeneralBevelResult> {
        if self.mesh().faces.is_empty() || self.mesh().vertices.is_empty() {
            return Err(MoldError::InvalidArgument(
                "general_bevel requires a non-empty mesh".into(),
            ));
        }
        let result = general_bevel_edges(self.mesh(), edges, width, segments, auto_clamp)?;
        self.commit_operation(
            "general_bevel",
            Operation::Game(GameOperation::LoadMesh {
                mesh: Box::new(result.mesh.clone()),
                replace: true,
                allow_self_intersections: false,
            }),
        )?;
        Ok(result)
    }

    /// Unwrap and pack `UV0` or lightmap `UV1` using the seam-aware sparse Conjugate-Gradient
    /// LSCM unwrapper and multi-angle conservative raster-footprint packer.
    pub fn unwrap_lscm_uv(&mut self, options: &LscmUnwrapOptions) -> Result<LscmUnwrapReport> {
        if self.mesh().faces.is_empty() || self.mesh().vertices.is_empty() {
            return Err(MoldError::InvalidArgument(
                "unwrap_lscm_uv requires a non-empty mesh".into(),
            ));
        }
        let mut unwrapped = self.mesh().clone();
        let report = unwrap_lscm_and_pack_all(&mut unwrapped, options)?;
        let req_id = self.next_request_id("unwrap_lscm_uv");
        let mut exec = ReferenceExecutor;
        self.document.apply(
            req_id,
            vec![Operation::Game(GameOperation::LoadMesh {
                mesh: Box::new(unwrapped),
                replace: true,
                allow_self_intersections: false,
            })],
            &mut exec,
        )?;
        if options.channel == 0 {
            self.lods.clear();
            self.baked_maps = None;
            self.embedded_textures.clear();
        }
        self.rebind_skin_if_present();
        Ok(report)
    }

    /// Automatically compute normalized linear-blend skinning weights for `bones` and attach the
    /// resulting [`character_skin::Definition`] to this model.
    pub fn auto_rig(
        mut self,
        bones: Vec<character_skin::Bone>,
        options: AutoSkinOptions,
    ) -> Result<Self> {
        if self.mesh().faces.is_empty() || self.mesh().vertices.is_empty() {
            return Err(MoldError::InvalidArgument(
                "auto_rig requires a non-empty mesh".into(),
            ));
        }
        let report = self.with_validated_mesh(|| {
            Ok(character_skin::auto_bind(
                self.mesh(),
                self.revision(),
                bones,
                &options,
            )?)
        })?;
        self.skin = Some(report.definition);
        Ok(self)
    }

    /// Generate a skeleton from a built-in [`RigPreset`] (`Biped`, `HeroBiped`, `SpineChain`, or
    /// `Hinge`) and automatically bind normalized skinning weights to this model.
    pub fn auto_rig_preset(
        self,
        preset: RigPreset,
        chain_bones: Option<usize>,
        options: AutoSkinOptions,
    ) -> Result<Self> {
        if self.mesh().faces.is_empty() || self.mesh().vertices.is_empty() {
            return Err(MoldError::InvalidArgument(
                "auto_rig_preset requires a non-empty mesh".into(),
            ));
        }
        let bones = character_skin::preset_bones(self.mesh(), preset, chain_bones)?;
        self.auto_rig(bones, options)
    }

    /// Bind skinning weights to `bones` via volumetric geodesic voxel heat-diffusion
    /// ([`character_skin::auto_bind_voxel_heat`]) so exterior air gaps act as zero-flux barriers
    /// preventing cross-limb weight bleed.
    pub fn auto_bind_voxel_heat(
        mut self,
        bones: Vec<character_skin::Bone>,
        options: VoxelHeatBindOptions,
    ) -> Result<Self> {
        if self.mesh().faces.is_empty() || self.mesh().vertices.is_empty() {
            return Err(MoldError::InvalidArgument(
                "auto_bind_voxel_heat requires a non-empty mesh".into(),
            ));
        }
        let rev = self.revision();
        let skeleton = character_skin::Definition {
            version: 1,
            binding: character_skin::Binding {
                source_revision: rev,
                vertex_count: self.mesh().vertices.len(),
                topology_fingerprint: String::new(),
                rest_fingerprint: String::new(),
            },
            bones,
            weights: Vec::new(),
            morph_targets: Vec::new(),
            clips: Vec::new(),
        };
        let skin = character_skin::auto_bind_voxel_heat(self.mesh(), &skeleton, &options)?;
        self.skin = Some(skin);
        Ok(self)
    }

    /// Generate skin-preserving simplified QEM LOD pairs `(PolyMesh, CharacterSkin)` for a rigged
    /// model at each requested triangle count in `target_triangles`.
    pub fn simplify_skinned_lods(
        &self,
        target_triangles: &[usize],
        preserve_uv_seams: bool,
    ) -> Result<Vec<(PolyMesh, character_skin::CharacterSkin)>> {
        let skin = self.skin.as_ref().ok_or_else(|| {
            MoldError::InvalidArgument(
                "simplify_skinned_lods requires a rigged model; call auto_rig or auto_bind_voxel_heat first"
                    .into(),
            )
        })?;
        if target_triangles.is_empty() {
            return Err(MoldError::InvalidArgument(
                "simplify_skinned_lods requires at least one target triangle count".into(),
            ));
        }
        let mut out = Vec::with_capacity(target_triangles.len());
        for &target in target_triangles {
            out.push(simplify_skinned_mesh(
                self.mesh(),
                skin,
                target,
                preserve_uv_seams,
            )?);
        }
        Ok(out)
    }

    /// Smooth existing skinning weights across all mesh vertices using Laplacian weight diffusion
    /// with [`WeightNormalization::NormalizeUnlocked`].
    pub fn smooth_skin_weights(mut self, iterations: u32, factor: f32) -> Result<Self> {
        let def = self.skin.as_ref().ok_or_else(|| {
            MoldError::InvalidArgument(
                "smooth_skin_weights requires a rigged model; call auto_rig or auto_rig_preset first"
                    .into(),
            )
        })?;
        let v_count = u32::try_from(self.mesh().vertices.len())
            .map_err(|_| MoldError::InvalidArgument("mesh vertex count exceeds u32".into()))?;
        let updated = character_weights::smooth_weights(
            self.mesh(),
            self.revision(),
            def,
            &WeightSmooth {
                vertices: (0..v_count).collect(),
                factor,
                iterations,
                locked_bones: Vec::new(),
                normalization: WeightNormalization::NormalizeUnlocked,
            },
        )?;
        self.skin = Some(updated);
        Ok(self)
    }

    /// Build and validate a keyframed skeletal animation [`Clip`] from `(time_sec, bone_deltas)`
    /// tuples and append it to this model's skin definition.
    ///
    /// Each `bone_deltas` entry maps a bone name to `(translation_delta, euler_rotation_deg)`
    /// relative to its rest local frame. Every key pose is validated with [`character_skin::deform`].
    #[allow(clippy::type_complexity)]
    pub fn add_animation_clip(
        mut self,
        name: impl Into<String>,
        keys: Vec<(f32, BTreeMap<String, ([f32; 3], [f64; 3])>)>,
    ) -> Result<Self> {
        let def = self.skin.as_ref().ok_or_else(|| {
            MoldError::InvalidArgument(
                "add_animation_clip requires a rigged model; call auto_rig or auto_rig_preset first"
                    .into(),
            )
        })?;
        let name = name.into();
        if keys.is_empty() {
            return Err(MoldError::InvalidArgument(format!(
                "animation clip '{name}' requires at least one keyframe"
            )));
        }
        let mut pose_keys = Vec::with_capacity(keys.len());
        for (time, bone_deltas) in keys {
            let pose = character_skin::pose_from_bone_deltas(def, &bone_deltas, BTreeMap::new())?;
            pose_keys.push(PoseKey { time, pose });
        }
        let clip = Clip {
            name: name.clone(),
            keys: pose_keys,
            events: Vec::new(),
        };
        let next_def = self.with_validated_mesh(|| {
            let reports =
                character_skin::validate_clip_poses(self.mesh(), self.revision(), def, &clip)?;
            for (key, report) in clip.keys.iter().zip(reports.iter()) {
                if !report.geometry_valid {
                    return Err(MoldError::InvalidArgument(format!(
                        "animation clip '{name}' key at time {} produced invalid pose geometry",
                        key.time
                    )));
                }
            }
            let mut next_def = def.clone();
            next_def.clips.push(clip);
            character_skin::validate(self.mesh(), self.revision(), &next_def)?;
            Ok(next_def)
        })?;
        self.skin = Some(next_def);
        Ok(self)
    }

    /// Generate a deterministic looping procedural skeletal animation [`Clip`] from an
    /// [`AnimationPreset`], validate every keyframe with [`character_skin::deform`], and append it
    /// to this model's skin definition.
    pub fn add_procedural_clip(
        &mut self,
        preset: AnimationPreset,
        duration_secs: f32,
        amplitude: f32,
        name: Option<&str>,
    ) -> Result<&mut Self> {
        let def = self.skin.as_ref().ok_or_else(|| {
            MoldError::InvalidArgument(
                "add_procedural_clip requires a rigged model; call auto_rig or auto_rig_preset first"
                    .into(),
            )
        })?;
        let clip = character_skin::procedural_clip(def, preset, duration_secs, amplitude, name)?;
        let next_def = self.with_validated_mesh(|| {
            let reports = character_skin::validate_clip_poses(
                self.mesh(),
                self.revision(),
                def,
                &clip,
            )?;
            for (key, report) in clip.keys.iter().zip(reports.iter()) {
                if !report.geometry_valid {
                    return Err(MoldError::InvalidArgument(format!(
                        "procedural animation clip '{}' key at time {} produced invalid pose geometry",
                        clip.name, key.time
                    )));
                }
            }
            let mut next_def = def.clone();
            next_def.clips.push(clip);
            character_skin::validate(self.mesh(), self.revision(), &next_def)?;
            Ok(next_def)
        })?;
        self.skin = Some(next_def);
        Ok(self)
    }

    /// Generate a validated procedural morph target from a [`MorphPreset`] and add or replace it
    /// on this model's skin definition.
    pub fn add_procedural_morph_target(
        &mut self,
        preset: MorphPreset,
        name: impl Into<String>,
        strength: f32,
    ) -> Result<&mut Self> {
        let mesh = self.document.mesh();
        let rev = self.document.revision();
        let allow_reuse = !self.has_alpha_mask_material();
        let def = self.skin.as_mut().ok_or_else(|| {
            MoldError::InvalidArgument(
                "add_procedural_morph_target requires a rigged model; call auto_rig or auto_rig_preset first"
                    .into(),
            )
        })?;
        mesh_model::spatial::with_intersection_audit_reuse(|| {
            if allow_reuse {
                mesh_model::spatial::remember_validated_mesh(mesh);
            }
            let target = character_skin::procedural_morph_target_for_skin(
                mesh,
                Some(&*def),
                preset,
                name,
                strength,
            )?;
            character_skin::add_or_replace_morph_target(mesh, rev, def, target)?;
            Ok::<(), MoldError>(())
        })?;
        Ok(self)
    }

    /// Build a sparse morph target from the vertex difference `deformed - self.mesh()` and add or
    /// replace it on this model's skin definition after unit-weight geometric validation.
    pub fn add_morph_target_from_mesh(
        &mut self,
        deformed: &PolyMesh,
        name: impl Into<String>,
        epsilon: f32,
    ) -> Result<&mut Self> {
        let mesh = self.document.mesh();
        let rev = self.document.revision();
        let allow_reuse = !self.has_alpha_mask_material();
        let def = self.skin.as_mut().ok_or_else(|| {
            MoldError::InvalidArgument(
                "add_morph_target_from_mesh requires a rigged model; call auto_rig or auto_rig_preset first"
                    .into(),
            )
        })?;
        let target = character_skin::morph_target_from_meshes(mesh, deformed, name, epsilon)?;
        mesh_model::spatial::with_intersection_audit_reuse(|| {
            if allow_reuse {
                mesh_model::spatial::remember_validated_mesh(mesh);
            }
            character_skin::add_or_replace_morph_target(mesh, rev, def, target)?;
            Ok::<(), MoldError>(())
        })?;
        Ok(self)
    }

    /// Add or replace an authored sparse morph target on this model's skin definition after
    /// unit-weight geometric validation.
    pub fn add_morph_target_deltas(
        &mut self,
        name: impl Into<String>,
        deltas: Vec<character_skin::MorphDelta>,
    ) -> Result<&mut Self> {
        let mesh = self.document.mesh();
        let rev = self.document.revision();
        let allow_reuse = !self.has_alpha_mask_material();
        let def = self.skin.as_mut().ok_or_else(|| {
            MoldError::InvalidArgument(
                "add_morph_target_deltas requires a rigged model; call auto_rig or auto_rig_preset first"
                    .into(),
            )
        })?;
        let target = character_skin::MorphTarget {
            name: name.into(),
            deltas,
        };
        mesh_model::spatial::with_intersection_audit_reuse(|| {
            if allow_reuse {
                mesh_model::spatial::remember_validated_mesh(mesh);
            }
            character_skin::add_or_replace_morph_target(mesh, rev, def, target)?;
            Ok::<(), MoldError>(())
        })?;
        Ok(self)
    }

    /// Evaluate a test pose from per-bone `(translation_delta, euler_rotation_deg)` deltas without
    /// mutating the model, returning the exact geometric [`character_skin::PoseReport`].
    pub fn test_pose(
        &self,
        bone_deltas: &BTreeMap<String, ([f32; 3], [f64; 3])>,
    ) -> Result<character_skin::PoseReport> {
        let def = self.skin.as_ref().ok_or_else(|| {
            MoldError::InvalidArgument(
                "test_pose requires a rigged model; call auto_rig or auto_rig_preset first".into(),
            )
        })?;
        let pose = character_skin::pose_from_bone_deltas(def, bone_deltas, BTreeMap::new())?;
        let deformed = self.with_validated_mesh(|| {
            Ok(character_skin::deform(
                self.mesh(),
                self.revision(),
                def,
                &pose,
            )?)
        })?;
        Ok(deformed.report)
    }

    /// Borrow the attached skinning and animation [`character_skin::Definition`], if rigged.
    pub fn skin_definition(&self) -> Option<&character_skin::Definition> {
        self.skin.as_ref()
    }

    /// Borrow the PBR material definitions stored on this model, keyed by face material slot ID.
    pub fn materials(&self) -> &BTreeMap<u32, Material> {
        &self.materials
    }

    /// Borrow the embedded PNG textures stored on this model (e.g. from procedural PBR synthesis,
    /// texture baking, or lossless `.glb` import).
    pub fn embedded_textures(&self) -> &EmbeddedTextures {
        &self.embedded_textures
    }

    /// Borrow the current validated logical [`PolyMesh`].
    pub fn mesh(&self) -> &PolyMesh {
        self.document.mesh()
    }

    /// Borrow the underlying [`Document`].
    pub fn document(&self) -> &Document {
        &self.document
    }

    /// Return the current monotonic document revision.
    pub fn revision(&self) -> u64 {
        self.document.revision()
    }

    /// Return the world-space axis-aligned bounding box `(min, max)`, or `None` if empty.
    pub fn bounds(&self) -> Option<([f32; 3], [f32; 3])> {
        let mut iter = self.mesh().vertices.values();
        let first = *iter.next()?;
        let mut lo = first;
        let mut hi = first;
        for p in iter {
            lo = std::array::from_fn(|k| lo[k].min(p[k]));
            hi = std::array::from_fn(|k| hi[k].max(p[k]));
        }
        Some((lo, hi))
    }

    /// Return the total triangulated triangle count of the current mesh.
    pub fn triangle_count(&self) -> Result<usize> {
        Ok(mesh_model::triangulate(self.mesh())?.mesh.triangles.len())
    }

    /// Compute the signed volume of the current mesh in `f64` using an anchored origin.
    pub fn signed_volume(&self) -> Result<f64> {
        let t = mesh_model::triangulate(self.mesh())?;
        let origin = t
            .mesh
            .positions
            .first()
            .copied()
            .unwrap_or([0.0; 3])
            .map(f64::from);
        let mut volume = 0.0_f64;
        for tri in &t.mesh.triangles {
            let [a, b, c] = tri.map(|i| t.mesh.positions[i as usize].map(f64::from));
            let oa = sub_f64(a, origin);
            let ob = sub_f64(b, origin);
            let oc = sub_f64(c, origin);
            volume += dot_f64(oa, cross_f64(ob, oc)) / 6.0;
        }
        Ok(volume)
    }

    /// Return the exact count of represented surface self-intersection diagnostics (0 when clean).
    pub fn self_intersections(&self) -> Result<usize> {
        Ok(self.document.spatial_index()?.intersections()?.len())
    }

    /// Return the Euler characteristic `V - E + sum(1 - holes_in_face)` of the current mesh.
    pub fn euler_characteristic(&self) -> i64 {
        let m = self.mesh();
        let v = m.vertices.len() as i64;
        let e = m.edges.len() as i64;
        let f: i64 = m
            .faces
            .values()
            .map(|face| 1 - face.hole_starts.len() as i64)
            .sum();
        v - e + f
    }

    /// Return the report from the most recent [`Model::smart_uv_unwrap`] call, if still valid.
    pub fn uv_report(&self) -> Option<&SmartUvReport> {
        self.last_uv_report.as_ref()
    }

    /// Return the vertex containment ratio (`0.0..=1.0`) from the most recent [`Model::fit_collision`].
    pub fn collider_containment(&self) -> Option<f32> {
        self.last_containment
    }

    /// Return the procedural or high-to-low PBR maps baked by the most recent
    /// [`Model::bake_pbr_maps`] or [`Model::bake_from_high_poly`] call.
    pub fn baked_maps(&self) -> Option<&BakedMaps> {
        self.baked_maps.as_ref()
    }

    /// Undo the most recent committed mutation. Returns `Ok(false)` when at the start of history.
    pub fn undo(&mut self) -> Result<bool> {
        if !self.document.can_undo() {
            return Ok(false);
        }
        self.document.undo()?;
        self.clear_derived_caches();
        Ok(true)
    }

    /// Redo the next undone mutation. Returns `Ok(false)` when at the tip of history.
    pub fn redo(&mut self) -> Result<bool> {
        if !self.document.can_redo() {
            return Ok(false);
        }
        self.document.redo()?;
        self.clear_derived_caches();
        Ok(true)
    }

    /// Encode this document (including full undo/redo history) into a `GEOMBIN1` v2 binary checkpoint.
    pub fn to_binary_checkpoint(&self) -> Result<Vec<u8>> {
        let (bytes, _report) = self.document.to_binary()?;
        Ok(bytes)
    }

    /// Export the current mesh as a Wavefront `.obj` string.
    pub fn to_obj_string(&self) -> Result<String> {
        mesh_to_obj_string(self.mesh(), &self.materials)
    }

    /// Materialize direct GPU-ready vertex/index/tangent buffers (`LOD0`, `LOD1..LODn`,
    /// deduplicated PBR materials, and physics colliders) into an [`EngineAsset`].
    pub fn to_engine_asset(&self, name: &str) -> Result<EngineAsset> {
        let lod_tuples: Vec<(usize, PolyMesh, f32, f32)> = self
            .lods
            .iter()
            .map(|l| {
                (
                    l.level,
                    l.mesh.clone(),
                    l.max_distance_error,
                    l.max_normal_error_deg,
                )
            })
            .collect();
        let collider_tuples: Vec<(String, String, PolyMesh)> = self
            .colliders
            .iter()
            .map(|c| (c.name.clone(), c.kind.clone(), c.mesh.clone()))
            .collect();
        let allow_alpha_mask_cards = self
            .materials
            .values()
            .any(|m| m.alpha_mode == Some(AlphaMode::Mask) && m.double_sided);
        let build = || {
            build_engine_asset(
                name,
                self.mesh(),
                &lod_tuples,
                &collider_tuples,
                &self.materials,
                self.last_uv_report.clone(),
                self.last_containment,
                self.baked_maps.clone(),
                self.embedded_textures.clone(),
            )
        };
        if allow_alpha_mask_cards {
            mesh_model::spatial::with_intersection_audit_reuse(|| {
                mesh_model::spatial::remember_validated_mesh(self.mesh());
                build()
            })
        } else {
            build()
        }
    }

    /// Export this complete asset (`LOD0`, `LOD1..LODn`, PBR materials, embedded baked textures,
    /// and colliders) as `.glb` bytes.
    pub fn to_glb_bytes(&self, name: &str) -> Result<Vec<u8>> {
        let lod_tuples: Vec<(usize, PolyMesh)> = self
            .lods
            .iter()
            .map(|l| (l.level, l.mesh.clone()))
            .collect();
        let collider_tuples: Vec<(String, String, PolyMesh)> = self
            .colliders
            .iter()
            .map(|c| (c.name.clone(), c.kind.clone(), c.mesh.clone()))
            .collect();
        let options = ExportOptions {
            materials: self.materials.clone(),
            pivot: [0.0; 3],
        };
        let allow_alpha_mask_cards = self
            .materials
            .values()
            .any(|m| m.alpha_mode == Some(AlphaMode::Mask) && m.double_sided);
        let export = || {
            export_glb_bundle(
                name,
                self.mesh(),
                &lod_tuples,
                &collider_tuples,
                &options,
                &self.embedded_textures,
            )
        };
        if allow_alpha_mask_cards {
            mesh_model::spatial::with_intersection_audit_reuse(|| {
                mesh_model::spatial::remember_validated_mesh(self.mesh());
                export()
            })
        } else {
            export()
        }
    }

    /// Write this complete asset as a `.glb` file and return the byte count written.
    pub fn write_glb(&self, name: &str, path: impl AsRef<Path>) -> Result<usize> {
        let bytes = self.to_glb_bytes(name)?;
        std::fs::write(path.as_ref(), &bytes)?;
        Ok(bytes.len())
    }

    /// Export this rigged model (mesh, materials, embedded textures, skeleton skin, inverse bind
    /// matrices, and animation clips) as a glTF 2.0 binary (`.glb`) buffer.
    pub fn to_skinned_glb_bytes(&self) -> Result<Vec<u8>> {
        let def = self.skin.as_ref().ok_or_else(|| {
            MoldError::InvalidArgument(
                "to_skinned_glb_bytes requires a rigged model; call auto_rig or auto_rig_preset first"
                    .into(),
            )
        })?;
        let options = ExportOptions {
            materials: self.materials.clone(),
            pivot: [0.0; 3],
        };
        let used_materials: std::collections::BTreeSet<u32> =
            self.mesh().faces.values().map(|f| f.material).collect();
        let referenced_uris: std::collections::BTreeSet<&str> = options
            .materials
            .iter()
            .filter(|(id, _)| used_materials.contains(id))
            .flat_map(|(_, mat)| {
                [
                    &mat.base_color_texture,
                    &mat.metallic_roughness_texture,
                    &mat.normal_texture,
                    &mat.occlusion_texture,
                ]
            })
            .flatten()
            .map(|t| t.uri.as_str())
            .collect();
        let filtered_textures: mesh_model::game::export::EmbeddedTextures = self
            .embedded_textures
            .iter()
            .filter(|(uri, _)| referenced_uris.contains(uri.as_str()))
            .map(|(uri, bytes)| (uri.clone(), bytes.clone()))
            .collect();
        let textures = if filtered_textures.len() == referenced_uris.len() {
            filtered_textures
        } else {
            mesh_model::game::export::EmbeddedTextures::new()
        };
        self.with_validated_mesh(|| {
            Ok(character_skin::glb_with_textures(
                self.mesh(),
                self.revision(),
                def,
                &options,
                &textures,
            )?)
        })
    }

    /// Export and write this rigged model as a skinned `.glb` file.
    pub fn write_skinned_glb(&self, path: impl AsRef<Path>) -> Result<()> {
        let bytes = self.to_skinned_glb_bytes()?;
        std::fs::write(path.as_ref(), bytes)?;
        Ok(())
    }

    /// Materialize direct GPU-ready vertex/index/tangent buffers plus 1:1 aligned `joints`,
    /// `weights`, skeleton `bones`, and animation `clips` into a [`SkinnedEngineAsset`].
    pub fn to_skinned_engine_asset(&self, name: impl Into<String>) -> Result<SkinnedEngineAsset> {
        let def = self.skin.as_ref().ok_or_else(|| {
            MoldError::InvalidArgument(
                "to_skinned_engine_asset requires a rigged model; call auto_rig or auto_rig_preset first"
                    .into(),
            )
        })?;
        self.with_validated_mesh(|| {
            character_skin::validate(self.mesh(), self.revision(), def)?;
            let name = name.into();
            let asset = self.to_engine_asset(&name)?;
            build_skinned_engine_asset(self.mesh(), asset, def)
        })
    }

    /// Export the current mesh as a binary STL (`.stl`) byte buffer with an ASCII `header`.
    pub fn to_stl_bytes(&self, header: &str) -> Result<Vec<u8>> {
        Ok(mesh_model::stl::to_binary_stl(self.mesh(), header)?)
    }

    /// Export the current mesh as an ASCII STL (`.stl`) string named `solid_name`.
    pub fn to_ascii_stl(&self, solid_name: &str) -> Result<String> {
        Ok(mesh_model::stl::to_ascii_stl(self.mesh(), solid_name)?)
    }

    /// Export and write the current mesh as a binary `.stl` file, returning the byte count written.
    pub fn write_stl(&self, path: impl AsRef<Path>) -> Result<usize> {
        let bytes = self.to_stl_bytes("Exported by Mold")?;
        std::fs::write(path.as_ref(), &bytes)?;
        Ok(bytes.len())
    }

    /// Export the current mesh as a single-object 3MF (`.3mf`) package named `name` in `unit`.
    pub fn to_3mf_bytes(&self, name: &str, unit: ThreeMfUnit) -> Result<Vec<u8>> {
        Ok(mesh_model::threemf::to_3mf(self.mesh(), name, unit)?)
    }

    /// Export and write the current mesh as a `.3mf` file, returning the byte count written.
    pub fn write_3mf(
        &self,
        name: &str,
        path: impl AsRef<Path>,
        unit: ThreeMfUnit,
    ) -> Result<usize> {
        let bytes = self.to_3mf_bytes(name, unit)?;
        std::fs::write(path.as_ref(), &bytes)?;
        Ok(bytes.len())
    }

    // --- Internal helpers ---

    fn from_import_report(report: ImportReport) -> Result<Self> {
        let document = Document::new(report.mesh)?;
        let rev = document.revision();
        let skin = match report.skin {
            Some(skin) => Some(character_skin::rebind(document.mesh(), rev, &skin)?),
            None => None,
        };
        Ok(Self {
            document,
            next_request: 0,
            materials: report.materials,
            material_names: report.material_names,
            lods: Vec::new(),
            colliders: Vec::new(),
            last_uv_report: None,
            last_containment: None,
            baked_maps: None,
            embedded_textures: report.embedded_textures,
            skin,
        })
    }

    pub(crate) fn export_materials(&self) -> &BTreeMap<u32, Material> {
        &self.materials
    }

    pub(crate) fn has_alpha_mask_material(&self) -> bool {
        self.materials
            .values()
            .any(|m| m.alpha_mode == Some(AlphaMode::Mask))
    }

    pub(crate) fn with_validated_mesh<T>(&self, f: impl FnOnce() -> Result<T>) -> Result<T> {
        mesh_model::spatial::with_intersection_audit_reuse(|| {
            if !self.has_alpha_mask_material() {
                mesh_model::spatial::remember_validated_mesh(self.mesh());
            }
            f()
        })
    }

    fn clear_derived_caches(&mut self) {
        self.lods.clear();
        self.colliders.clear();
        self.last_uv_report = None;
        self.last_containment = None;
        self.baked_maps = None;
        self.embedded_textures.clear();
        self.skin = None;
    }

    fn rebind_skin_if_present(&mut self) {
        if let Some(ref def) = self.skin {
            self.skin = character_skin::rebind(self.mesh(), self.revision(), def).ok();
        }
    }

    fn next_request_id(&mut self, tag: &str) -> String {
        self.next_request = self.next_request.wrapping_add(1);
        format!(
            "mold-r{}-{tag}-{}",
            self.document.revision(),
            self.next_request
        )
    }

    fn commit_operation(&mut self, tag: &str, operation: Operation) -> Result<()> {
        let req_id = self.next_request_id(tag);
        let mut exec = ReferenceExecutor;
        self.document.apply(req_id, vec![operation], &mut exec)?;
        self.clear_derived_caches();
        Ok(())
    }

    fn commit_commands(&mut self, tag: &str, commands: Vec<Command>) -> Result<()> {
        let req_id = self.next_request_id(tag);
        let mut exec = ReferenceExecutor;
        self.document.apply_commands(req_id, commands, &mut exec)?;
        self.clear_derived_caches();
        Ok(())
    }

    fn apply_sculpt_edit(mut self, tag: &str, edit: GameEdit) -> Result<Self> {
        let all_faces = self.all_faces(tag)?;
        let faces_to_triangulate: Vec<FaceId> = self
            .mesh()
            .faces
            .iter()
            .filter_map(|(&fid, face)| {
                (face.vertices.len() > 4 || !face.hole_starts.is_empty()).then_some(fid)
            })
            .collect();

        if faces_to_triangulate.is_empty() {
            self.commit_operation(
                tag,
                Operation::Game(GameOperation::Edit {
                    faces: all_faces,
                    edit,
                }),
            )?;
            return Ok(self);
        }

        let (lo, hi) = mesh_aabb_f64(self.mesh()).ok_or_else(|| {
            MoldError::InvalidArgument(format!("{tag} requires a non-empty mesh"))
        })?;
        let mut commands = Vec::with_capacity(
            faces_to_triangulate
                .len()
                .div_ceil(MAX_TRIANGULATE_FACES_BATCH)
                + 1,
        );
        for chunk in faces_to_triangulate.chunks(MAX_TRIANGULATE_FACES_BATCH) {
            commands.push(Command::Operation {
                operation: Operation::TriangulateFaces {
                    faces: chunk.to_vec(),
                },
                output_prefix: None,
            });
        }
        commands.push(Command::ApplyToTarget {
            target: Target {
                source: Source::Query {
                    query: Query::FaceBounds {
                        min: [lo[0] - 1.0, lo[1] - 1.0, lo[2] - 1.0],
                        max: [hi[0] + 1.0, hi[1] + 1.0, hi[2] + 1.0],
                        mode: BoundsMode::Contained,
                    },
                },
                entity_kind: EntityKind::Face,
                min_count: 1,
                max_count: 100_000,
            },
            operation: SelectionOperation::Game { edit },
            output_prefix: None,
        });
        self.commit_commands(tag, commands)?;
        Ok(self)
    }

    fn store_baked_maps(&mut self, maps: BakedMaps) {
        self.embedded_textures.remove("baked_ao.png");
        self.embedded_textures.remove("baked_curvature.png");
        self.embedded_textures.remove("baked_normal.png");

        if let Some(ref ao_png) = maps.ao_png {
            self.embedded_textures
                .insert("baked_ao.png".into(), ao_png.clone());
        }
        if let Some(ref curvature_png) = maps.curvature_png {
            self.embedded_textures
                .insert("baked_curvature.png".into(), curvature_png.clone());
        }
        if let Some(ref normal_png) = maps.normal_png {
            self.embedded_textures
                .insert("baked_normal.png".into(), normal_png.clone());
        }

        if self.materials.is_empty() {
            self.materials.insert(
                0,
                Material {
                    name: Some("default".into()),
                    ..Default::default()
                },
            );
            self.material_names.insert("default".into(), 0);
        }

        for mat in self.materials.values_mut() {
            if maps.ao_png.is_some() {
                mat.occlusion_texture = Some(TextureReference {
                    uri: "baked_ao.png".into(),
                    tex_coord: 0,
                });
            } else if mat
                .occlusion_texture
                .as_ref()
                .is_some_and(|t| t.uri == "baked_ao.png")
            {
                mat.occlusion_texture = None;
            }
            if maps.normal_png.is_some() {
                mat.normal_texture = Some(TextureReference {
                    uri: "baked_normal.png".into(),
                    tex_coord: 0,
                });
            } else if mat
                .normal_texture
                .as_ref()
                .is_some_and(|t| t.uri == "baked_normal.png")
            {
                mat.normal_texture = None;
            }
        }

        self.baked_maps = Some(maps);
    }

    fn prune_unused_embedded_textures(&mut self) {
        if self.embedded_textures.is_empty() {
            return;
        }
        let used_slots: BTreeSet<u32> = self
            .document
            .mesh()
            .faces
            .values()
            .map(|f| f.material)
            .collect();
        let referenced_uris: BTreeSet<&str> = self
            .materials
            .iter()
            .filter(|(slot, _)| used_slots.contains(slot))
            .flat_map(|(_, mat)| {
                [
                    mat.base_color_texture.as_ref(),
                    mat.metallic_roughness_texture.as_ref(),
                    mat.normal_texture.as_ref(),
                    mat.occlusion_texture.as_ref(),
                ]
            })
            .flatten()
            .map(|t| t.uri.as_str())
            .collect();
        self.embedded_textures
            .retain(|uri, _| referenced_uris.contains(uri.as_str()));
    }

    fn all_vertices(&self, op: &str) -> Result<Vec<VertexId>> {
        if self.mesh().vertices.is_empty() {
            return Err(MoldError::InvalidArgument(format!(
                "{op} requires a non-empty mesh"
            )));
        }
        Ok(self.mesh().vertices.keys().copied().collect())
    }

    fn all_faces(&self, op: &str) -> Result<Vec<FaceId>> {
        if self.mesh().faces.is_empty() {
            return Err(MoldError::InvalidArgument(format!(
                "{op} requires a non-empty mesh"
            )));
        }
        Ok(self.mesh().faces.keys().copied().collect())
    }

    fn upward_terrain_faces(&self, op: &str) -> Result<Vec<FaceId>> {
        if self.mesh().faces.is_empty() {
            return Err(MoldError::InvalidArgument(format!(
                "{op} requires a non-empty terrain mesh"
            )));
        }
        let faces = self.select_faces_by_normal([0.0, 0.0, 1.0], 0.1)?;
        if faces.is_empty() {
            return Err(MoldError::InvalidArgument(format!(
                "{op} found no upward-facing terrain faces (nz > 0.1)"
            )));
        }
        Ok(faces)
    }

    fn z_deform_frame(&self, op: &str) -> Result<([f32; 3], f32)> {
        let (lo, hi) = mesh_aabb_f64(self.mesh())
            .ok_or_else(|| MoldError::InvalidArgument(format!("{op} requires a non-empty mesh")))?;
        let center = [
            0.5 * (lo[0] + hi[0]),
            0.5 * (lo[1] + hi[1]),
            0.5 * (lo[2] + hi[2]),
        ];
        let origin = to_f32_vec3(center, "deformation origin")?;
        let half_z = (hi[2] - f64::from(origin[2]))
            .abs()
            .max((f64::from(origin[2]) - lo[2]).abs());
        let length = ((2.0 * half_z * (1.0 + 1e-5)).max(1e-3)) as f32;
        if !length.is_finite() || length <= 0.0 {
            return Err(MoldError::InvalidArgument(
                "deformation Z extent exceeds finite positive f32 range".into(),
            ));
        }
        Ok((origin, length))
    }

    fn assign_material_inner(
        mut self,
        name: &str,
        faces: Vec<FaceId>,
        material: PbrMaterial,
        targeting_all: bool,
    ) -> Result<Self> {
        let clean_name = name.trim();
        if clean_name.is_empty()
            || clean_name.len() > 256
            || clean_name.chars().any(char::is_control)
        {
            return Err(MoldError::InvalidArgument(
                "material name must be non-empty, <= 256 bytes, and contain no control characters"
                    .into(),
            ));
        }
        material.validate()?;
        let mut export_mat = material.into_export_material();
        export_mat.name = Some(clean_name.to_owned());

        let slot = if let Some(&existing) = self.material_names.get(clean_name) {
            existing
        } else if targeting_all && self.materials.is_empty() {
            0
        } else if self.materials.is_empty() {
            let slot_zero_in_use = self.mesh().faces.values().any(|f| f.material == 0);
            u32::from(slot_zero_in_use)
        } else {
            self.materials
                .keys()
                .copied()
                .max()
                .and_then(|m| m.checked_add(1))
                .ok_or_else(|| {
                    MoldError::InvalidArgument("material slot counter exhausted".into())
                })?
        };

        let req_id = self.next_request_id("assign_material");
        let mut exec = ReferenceExecutor;
        self.document.apply(
            req_id,
            vec![Operation::SetMaterial {
                faces,
                material: slot,
            }],
            &mut exec,
        )?;

        self.material_names
            .retain(|k, v| *v != slot || k == clean_name);
        self.materials.insert(slot, export_mat);
        self.material_names.insert(clean_name.to_owned(), slot);
        self.lods.clear();
        self.rebind_skin_if_present();
        Ok(self)
    }
}

// --- Pure geometry helpers ---

fn sub_f64(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot_f64(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross_f64(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn normalize_f64(v: [f64; 3], label: &str) -> Result<[f64; 3]> {
    if v.iter().any(|x| !x.is_finite()) {
        return Err(MoldError::InvalidArgument(format!(
            "{label} must contain finite coordinates"
        )));
    }
    let len = dot_f64(v, v).sqrt();
    if !len.is_finite() || len <= 1e-12 {
        return Err(MoldError::InvalidArgument(format!(
            "{label} must be nonzero"
        )));
    }
    Ok([v[0] / len, v[1] / len, v[2] / len])
}

fn to_f32_vec3(v: [f64; 3], label: &str) -> Result<[f32; 3]> {
    let out = [v[0] as f32, v[1] as f32, v[2] as f32];
    if out.iter().any(|x| !x.is_finite()) {
        return Err(MoldError::InvalidArgument(format!(
            "{label} exceeds finite f32 range"
        )));
    }
    Ok(out)
}

fn to_f32_mat3(m: [[f64; 3]; 3]) -> Result<[[f32; 3]; 3]> {
    let out = [
        [m[0][0] as f32, m[0][1] as f32, m[0][2] as f32],
        [m[1][0] as f32, m[1][1] as f32, m[1][2] as f32],
        [m[2][0] as f32, m[2][1] as f32, m[2][2] as f32],
    ];
    if out.iter().flatten().any(|x| !x.is_finite()) {
        return Err(MoldError::InvalidArgument(
            "transform matrix exceeds finite f32 range".into(),
        ));
    }
    Ok(out)
}

fn sin_cos_degrees(degrees: f64) -> (f64, f64) {
    match degrees.rem_euclid(360.0) {
        0.0 => (0.0, 1.0),
        90.0 => (1.0, 0.0),
        180.0 => (0.0, -1.0),
        270.0 => (-1.0, 0.0),
        _ => degrees.to_radians().sin_cos(),
    }
}

fn mat_mul(a: [[f64; 3]; 3], b: [[f64; 3]; 3]) -> [[f64; 3]; 3] {
    std::array::from_fn(|r| {
        std::array::from_fn(|c| a[r][0] * b[0][c] + a[r][1] * b[1][c] + a[r][2] * b[2][c])
    })
}

fn euler_xyz_matrix_f64(rot_deg: [f64; 3]) -> [[f64; 3]; 3] {
    let (sx, cx) = sin_cos_degrees(rot_deg[0]);
    let (sy, cy) = sin_cos_degrees(rot_deg[1]);
    let (sz, cz) = sin_cos_degrees(rot_deg[2]);
    let rx = [[1.0, 0.0, 0.0], [0.0, cx, -sx], [0.0, sx, cx]];
    let ry = [[cy, 0.0, sy], [0.0, 1.0, 0.0], [-sy, 0.0, cy]];
    let rz = [[cz, -sz, 0.0], [sz, cz, 0.0], [0.0, 0.0, 1.0]];
    mat_mul(rz, mat_mul(ry, rx))
}

fn edge_key(pair: [VertexId; 2]) -> [VertexId; 2] {
    if pair[0] < pair[1] {
        pair
    } else {
        [pair[1], pair[0]]
    }
}

fn face_outer_ring(face: &PolyFace) -> &[VertexId] {
    let outer_end = face
        .hole_starts
        .first()
        .map_or(face.vertices.len(), |&n| n as usize);
    &face.vertices[..outer_end]
}

fn face_area_and_normal_f64(mesh: &PolyMesh, face_id: FaceId) -> Result<(f64, [f64; 3])> {
    let face = mesh
        .faces
        .get(&face_id)
        .ok_or_else(|| MoldError::InvalidArgument(format!("face {} not found", face_id.0)))?;
    let outer = face_outer_ring(face);
    if outer.len() < 3 {
        return Err(MoldError::InvalidArgument(format!(
            "face {} has fewer than 3 outer vertices",
            face_id.0
        )));
    }
    let mut n = [0.0_f64; 3];
    for i in 0..outer.len() {
        let a = mesh
            .vertices
            .get(&outer[i])
            .ok_or_else(|| MoldError::InvalidArgument(format!("vertex {} missing", outer[i].0)))?;
        let b = mesh
            .vertices
            .get(&outer[(i + 1) % outer.len()])
            .ok_or_else(|| {
                MoldError::InvalidArgument(format!(
                    "vertex {} missing",
                    outer[(i + 1) % outer.len()].0
                ))
            })?;
        let (ax, ay, az) = (f64::from(a[0]), f64::from(a[1]), f64::from(a[2]));
        let (bx, by, bz) = (f64::from(b[0]), f64::from(b[1]), f64::from(b[2]));
        n[0] += (ay - by) * (az + bz);
        n[1] += (az - bz) * (ax + bx);
        n[2] += (ax - bx) * (ay + by);
    }
    let len = dot_f64(n, n).sqrt();
    if !len.is_finite() || len <= 1e-12 {
        return Err(MoldError::InvalidArgument(
            "face normal must be nonzero".into(),
        ));
    }
    Ok((0.5 * len, [n[0] / len, n[1] / len, n[2] / len]))
}

fn outer_edge_outward(
    mesh: &PolyMesh,
    a: VertexId,
    b: VertexId,
    n_face: [f64; 3],
) -> Option<[f64; 3]> {
    let pa = mesh.vertices.get(&a)?;
    let pb = mesh.vertices.get(&b)?;
    let e = [
        f64::from(pb[0]) - f64::from(pa[0]),
        f64::from(pb[1]) - f64::from(pa[1]),
        f64::from(pb[2]) - f64::from(pa[2]),
    ];
    let e_unit = normalize_f64(e, "cap edge").ok()?;
    normalize_f64(cross_f64(e_unit, n_face), "cap outward").ok()
}

fn build_edge_face_incidence(mesh: &PolyMesh) -> Result<BTreeMap<[VertexId; 2], Vec<FaceId>>> {
    let mut incidence = BTreeMap::<[VertexId; 2], Vec<FaceId>>::new();
    for (&fid, face) in &mesh.faces {
        for (i, j) in face.boundary_corner_pairs()? {
            incidence
                .entry(edge_key([face.vertices[i], face.vertices[j]]))
                .or_default()
                .push(fid);
        }
    }
    Ok(incidence)
}

fn mesh_aabb_f64(mesh: &PolyMesh) -> Option<([f64; 3], [f64; 3])> {
    let mut iter = mesh.vertices.values();
    let first = iter.next()?;
    let mut min = first.map(f64::from);
    let mut max = min;
    for p in iter {
        let q = p.map(f64::from);
        min = std::array::from_fn(|k| min[k].min(q[k]));
        max = std::array::from_fn(|k| max[k].max(q[k]));
    }
    Some((min, max))
}

fn seam_relaxed_lod_source(source: &PolyMesh) -> PolyMesh {
    let mut relaxed = source.clone();
    for edge in relaxed.edges.values_mut() {
        edge.seam = false;
        edge.crease = 0.0;
    }
    relaxed.game_attributes.uv1.clear();
    relaxed.game_attributes.colors.clear();
    for face in relaxed.faces.values_mut() {
        face.corner_uvs.fill([0.0, 0.0]);
        face.shading = FaceShading::Flat;
    }
    relaxed
}

fn has_degenerate_uv0(mesh: &PolyMesh) -> bool {
    for f in mesh.faces.values() {
        let Ok(tris) = mesh_model::face_triangles(mesh, f) else {
            return true;
        };
        for tri in tris {
            let uv = tri.map(|i| f.corner_uvs[i]);
            let det = (f64::from(uv[1][0]) - f64::from(uv[0][0]))
                * (f64::from(uv[2][1]) - f64::from(uv[0][1]))
                - (f64::from(uv[1][1]) - f64::from(uv[0][1]))
                    * (f64::from(uv[2][0]) - f64::from(uv[0][0]));
            if !det.is_finite() || det.abs() <= 1e-18 {
                return true;
            }
        }
    }
    false
}

fn ensure_valid_lod_uvs(mesh: &mut PolyMesh) {
    let faces: Vec<FaceId> = mesh.faces.keys().copied().collect();
    for margin in [0.01_f32, 0.002, 0.0] {
        let opts = SmartUvOptions {
            margin,
            ..SmartUvOptions::default()
        };
        if smart_unwrap_and_pack(mesh, &faces, &opts).is_ok() && !has_degenerate_uv0(mesh) {
            return;
        }
    }
    if let Ok(plan) = mesh_model::plan(
        mesh,
        &Operation::Game(GameOperation::Edit {
            faces,
            edit: GameEdit::ProjectUv {
                projection: mesh_model::game::Projection::Box { scale: 1.0 },
                channel: 0,
            },
        }),
    ) && let Ok(projected) = mesh_model::evaluate_reference(&plan)
    {
        *mesh = projected;
    }
}

fn sanitize_texture_prefix(name: &str) -> String {
    let sanitized: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = sanitized.trim_matches('_');
    if trimmed.is_empty() {
        "material".to_owned()
    } else {
        trimmed.to_owned()
    }
}
