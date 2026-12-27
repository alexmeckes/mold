//! Bounded game-asset operations. Open surfaces are valid modeling inputs.
use super::*;
pub mod assembly_export;
pub mod bake;
pub use bake::{
    BakeOptions, BakedMaps, ExtendedBakeOptions, ExtendedBakedMaps, HighPolySource,
    HighToLowBakeOptions, MAX_BAKE_SIZE, bake_extended_maps, bake_high_to_low,
    bake_procedural_maps,
};
pub mod material_graph;
pub use material_graph::{
    BlendMode, ColorStop, MatNode, MaterialGraph, MaterialGraphMaps, MaterialGraphOptions, MathOp,
    OutputPbrPins, PinType, VoronoiMode, evaluate_material_graph, mossy_carved_stone_graph,
    stitched_leather_graph, worn_painted_armor_graph,
};
pub use mesh_textures::bc7;
pub use mesh_textures::etc2;
pub use mesh_textures::texture_compress;
pub use texture_compress::{
    BcnFormat, Etc2Mode, KTX2_IDENTIFIER, Ktx2LevelInfo, Ktx2Summary, MipLevel, TextureBlockFormat,
    VK_FORMAT_BC1_RGB_SRGB_BLOCK, VK_FORMAT_BC1_RGB_UNORM_BLOCK, VK_FORMAT_BC4_UNORM_BLOCK,
    VK_FORMAT_BC5_UNORM_BLOCK, VK_FORMAT_BC7_SRGB_BLOCK, VK_FORMAT_BC7_UNORM_BLOCK,
    VK_FORMAT_ETC2_R8G8B8_SRGB_BLOCK, VK_FORMAT_ETC2_R8G8B8_UNORM_BLOCK, bc7_block_mode,
    compute_psnr_u8, compute_rmse_u8, decode_bc1_block, decode_bc1_image, decode_bc4_block,
    decode_bc4_image, decode_bc5_image, decode_bc7_block, decode_bc7_image_rgba, decode_etc2_block,
    decode_etc2_image_rgb, decode_etc2_image_rgba, encode_bc1_block, encode_bc1_image,
    encode_bc1_image_rgba, encode_bc4_block, encode_bc4_image, encode_bc5_image, encode_bc7_block,
    encode_bc7_image_rgb, encode_bc7_image_rgba, encode_etc2_block, encode_etc2_h_mode,
    encode_etc2_image_rgb, encode_etc2_image_rgba, encode_etc2_indiv_or_diff, encode_etc2_planar,
    encode_etc2_t_mode, etc2_block_mode, extract_ktx2_level, generate_mipmaps_gray,
    generate_mipmaps_rg, generate_mipmaps_rgb, generate_mipmaps_rgba, inspect_ktx2,
    mip_level_count, rgb_to_rg, write_ktx2_bc1, write_ktx2_bc4, write_ktx2_bc5, write_ktx2_bc7,
    write_ktx2_etc2,
};
pub mod synth;
pub use synth::{
    DecalKind, DecalSpec, MaterialPreset, MaterialSynthOptions, SynthesizedMaterialMaps,
    TopCoatKind, apply_synthesized_maps_to_material, synthesize_pbr_material,
};
pub mod env_props;
pub use env_props::{
    CableStyle, CatenaryCableOptions, FoliageCardAsset, FoliageCardKind, FoliageCardOptions,
    build_catenary_cable, build_foliage_cards,
};
pub mod foliage;
pub use foliage::{
    FoliageAsset, FoliageAtlas, FoliageParams, FoliageSpecies, FoliageStats, generate_foliage,
};
pub mod character_hair;
pub use character_hair::{
    HairAsset, HairGeometryMode, HairOptions, HairStyle, MirrorAxis, MirrorWeldOptions,
    MirrorWeldReport, build_character_hair, mirror_weld_mesh,
};
pub mod sdf_blend;
pub use sdf_blend::{
    SdfBlendOptions, SdfBlendResult, SdfBoolOp, SdfNode, SdfPrimitiveKind, build_sdf_blend_mesh,
};
pub mod voxel_remesh;
pub use voxel_remesh::{
    VoxelRemeshOptions, VoxelRemeshResult, shell_closed_solid, voxel_remesh_mesh, voxel_remesh_soup,
};
pub mod character_base;
pub use character_base::{
    CharacterArchetype, CharacterBaseOptions, CharacterBaseResult, CharacterPose, CharacterSocket,
    GarmentShellOptions, GarmentShellResult, build_character_base, extract_garment_shell,
};
pub mod character_paint;
pub use character_paint::{
    BeltPaintSpec, CharacterPaintPreset, CharacterPaintResult, CharacterPaintSpec,
    CharacterZoneMaterial, CharacterZoneRule, CharacterZoneTarget, FacialPaintSpec,
    synthesize_character_pbr,
};
pub mod character_garment;
pub mod character_hardsurface;
pub mod character_pbr;
pub mod character_sculpt_mesh;
pub mod character_subd;
pub use character_garment::{BodyRegionPreset, GarmentKind, fit_garment_shell};
pub use character_hardsurface::{
    CharacterPartOptions, CharacterPartSpec, LoftRing, WeaponPreset, build_character_part,
};
pub use character_pbr::{
    CharacterMaterialOptions, CharacterMaterialStyle, CharacterPbrOutput, TrimEdgeMode,
    bake_cross_subtool_ao_and_curvature, bake_smart_material_maps, normalize_face_uvs,
    pack_rgb_atlas, rasterize_ao_curvature_into_textures,
    rasterize_ao_curvature_into_textures_blended,
    synthesize_character_pbr as synthesize_smart_character_pbr,
};
pub use character_sculpt_mesh::{
    BoneStation, BootStyle, CrossSectionKind, GnollHeadPartKind, HandPose, HeadPartKind,
    SculptMeshOptions, SculptMeshSpec, SkullPartKind, build_sculpt_mesh,
};
pub use character_subd::{SubdCageOptions, SubdUvMode, build_subd_cage};
#[cfg(test)]
mod character_studio_tests;
pub mod quad_retopo;
pub use quad_retopo::{QuadRetopoOptions, QuadRetopoResult, quad_retopo_mesh};
pub mod character_compose;
pub use character_compose::{
    CharacterPartInput, ComposeCharacterOptions, ComposedCharacterResult, compose_skinned_character,
};
pub mod wardrobe;
pub use wardrobe::{
    BodyMaskReport, ClipFrameClippingSample, EquipmentFitReport, EquipmentPieceInput,
    EquipmentSetValidationReport, EquipmentSlot, EquipmentValidationOptions, FitEquipmentOptions,
    FittedEquipmentResult, MaskBodyRegionsOptions, MaskedBodyResult, PieceTexelDensity,
    PoseClippingOptions, PoseClippingReport, ResolveClippingOptions, ResolveClippingResult,
    SkinningEvalMode, SocketAlignmentCheck, audit_pose_clipping, fit_equipment_to_body,
    kiln_to_mold_position, mask_body_regions, mold_to_kiln_position, resolve_pose_clipping,
    validate_equipment_set,
};
pub mod world_kit;
pub use world_kit::{
    ModularKitOptions, ModularKitOutput, ModularPiece, ModularPieceKind, TerrainTile,
    TiledTerrainOptions, TiledTerrainOutput, build_modular_kit, build_tiled_terrain,
};
pub mod multires;
pub use multires::{
    MAX_MULTIRES_LEVELS, MultiresBakedMaps, MultiresBrushKind, MultiresBrushOp, MultiresMesh,
    MultiresSculptStats, catmull_clark_step,
};
pub mod remix;
pub use remix::{
    LodEntry, PrebakedRemixTextures, PreparedRemixMesh, RemixOptions, RemixReport,
    RemixTextureCompression, RemixUvMode, RemixedAsset, finalize_remix_asset,
    prepare_remix_low_poly, remix_mesh,
};
pub mod surface_detail;
pub use surface_detail::{
    DetailPlacementMode, DetailStampKind, FaceBarycentricAnchor, StampedTangentFrame,
    SurfaceDetailReport, SurfaceDetailSpec, stamp_surface_details,
};
pub mod sculpt;
pub use sculpt::{SculptBrushKind, SculptFalloff, SculptNoiseKind, SculptSymmetry};
mod build;
mod heightfield;
pub use heightfield::HeightfieldDiagonal;
mod curves;
pub mod derived;
mod edit;
mod prism_fillet;
mod quad_sphere;
mod region_edit;
mod rounded_box;
mod spherical_cap;
pub use region_edit::{RegionCap, extract};
pub mod curved_uv;
pub mod uv_authoring;
pub use uv_authoring::UvPin;
pub mod export;
mod quad;
pub mod uv;
pub use uv::{SmartUvOptions, SmartUvReport, inspect_smart_uv_report, smart_unwrap_and_pack};
pub mod uv_diagnostics;
pub mod uv_quality;
mod uv_strip;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Attributes {
    #[serde(
        default,
        deserialize_with = "deserialize_id_map",
        skip_serializing_if = "BTreeMap::is_empty"
    )]
    pub colors: BTreeMap<FaceId, Vec<[f32; 4]>>,
    #[serde(
        default,
        deserialize_with = "deserialize_id_map",
        skip_serializing_if = "BTreeMap::is_empty"
    )]
    pub uv1: BTreeMap<FaceId, Vec<[f32; 2]>>,
}
impl Attributes {
    pub fn is_empty(&self) -> bool {
        self.colors.is_empty() && self.uv1.is_empty()
    }
    pub fn validate(&self, m: &PolyMesh) -> Result<(), ModelError> {
        self.validate_faces(&m.faces)
    }

    /// Corner fields depend on face identity and cardinality, not coordinate storage.
    pub(crate) fn validate_faces(
        &self,
        faces: &BTreeMap<FaceId, PolyFace>,
    ) -> Result<(), ModelError> {
        for (id, values) in &self.colors {
            if faces
                .get(id)
                .is_none_or(|f| f.vertices.len() != values.len())
                || values
                    .iter()
                    .flatten()
                    .any(|x| !x.is_finite() || !(0.0..=1.0).contains(x))
            {
                return Err(invalid(
                    "corner colors require live face, one RGBA per corner, finite values in 0..1",
                ));
            }
        }
        for (id, values) in &self.uv1 {
            if faces
                .get(id)
                .is_none_or(|f| f.vertices.len() != values.len())
                || values.iter().flatten().any(|x| !x.is_finite())
            {
                return Err(invalid(
                    "UV1 requires live face and one finite UV per corner",
                ));
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Surface {
    SphericalCap {
        rim_diameter: f64,
        rise: f64,
        segments: u32,
        rings: u32,
        capped: bool,
    },
    BezierSweep {
        control_points: [[f32; 3]; 4],
        segments: u32,
        sides: u32,
        radius: [f32; 2],
        width: [f32; 2],
        roll: [f32; 2],
        up: [f32; 3],
        capped: bool,
    },
    Heightfield {
        size: [f32; 2],
        divisions: [u32; 2],
        heights: Vec<f32>,
        diagonal: HeightfieldDiagonal,
        base: Option<f32>,
    },
    Grid {
        size: [f32; 2],
        divisions: [u32; 2],
    },
    RoundedBox {
        size: [f32; 3],
        radius: f32,
        segments: u32,
    },
    QuadSphere {
        radii: [f32; 3],
        divisions: u32,
    },
    SegmentedBox {
        size: [f32; 3],
        divisions: [u32; 3],
    },
    Disc {
        radius: f32,
        segments: u32,
    },
    Ring {
        outer_radius: f32,
        inner_radius: f32,
        segments: u32,
    },
    Wedge {
        size: [f32; 3],
    },
    Icosphere {
        radius: f32,
        subdivisions: u32,
    },
    Ribbon {
        points: Vec<[f32; 3]>,
        width: f32,
        up: [f32; 3],
    },
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Projection {
    Planar {
        origin: [f32; 3],
        u: [f32; 3],
        v: [f32; 3],
    },
    Box {
        scale: f32,
    },
    Cylindrical {
        origin: [f32; 3],
        radius: f32,
        height: f32,
    },
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Edit {
    ConformalUv {
        channel: u32,
        pins: Vec<UvPin>,
    },
    StitchUv {
        channel: u32,
        face_index: u32,
        corner: u32,
    },
    PackUvDensity {
        channel: u32,
        pixels_per_unit: f32,
        texture_size: [u32; 2],
        padding_pixels: u32,
    },
    DuplicateRegion {
        offset: [f32; 3],
        cap: RegionCap,
    },
    SeparateRegion {
        offset: [f32; 3],
        cap: RegionCap,
    },
    CutRegion {
        origin: [f32; 3],
        normal: [f32; 3],
    },
    ConnectCorners {
        first: u32,
        second: u32,
    },
    UnwrapDisk {
        channel: u32,
        padding: f32,
    },
    UnwrapCharts {
        padding: f32,
        channel: u32,
    },
    UnfoldUvStrip {
        channel: u32,
        texture_size: [u32; 2],
        pixels_per_unit: f64,
        start_edge: [[f64; 3]; 2],
        anchor: [f64; 3],
        #[serde(default, skip_serializing_if = "Option::is_none")]
        seam_edge: Option<[[f64; 3]; 2]>,
        #[serde(
            default = "uv_strip::default_rows",
            skip_serializing_if = "uv_strip::is_default_rows"
        )]
        rows: u32,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        seam_path: Vec<[f64; 3]>,
    },
    StraightenPlanarUv {
        channel: u32,
        texture_size: [u32; 2],
        pixels_per_unit: f64,
        direction_edge: [[f64; 3]; 2],
        anchor: [f64; 3],
    },
    TexelDensity {
        channel: u32,
        pixels_per_unit: f32,
        texture_size: [u32; 2],
    },
    Weld {
        tolerance: f32,
    },
    MirrorWeld {
        origin: [f32; 3],
        normal: [f32; 3],
        tolerance: f32,
    },
    FillBoundaries {
        material: u32,
    },
    Solidify {
        thickness: f32,
        material: u32,
    },
    TransformFalloff {
        center: [f32; 3],
        radius: f32,
        matrix: [[f32; 3]; 3],
        offset: [f32; 3],
    },
    Flatten {
        origin: [f32; 3],
        normal: [f32; 3],
        strength: f32,
    },
    Relax {
        iterations: u32,
        strength: f32,
        pin_boundary: bool,
    },
    Displace {
        amplitude: f32,
        frequency: f32,
        seed: u32,
        direction: [f32; 3],
    },
    ProjectUv {
        projection: Projection,
        channel: u32,
    },
    UnwrapPack {
        padding: f32,
        channel: u32,
    },
    SmartUnwrapPack {
        angle_limit_deg: f32,
        margin: f32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        texel_density: Option<f32>,
        texture_size: u32,
    },
    PackUv {
        padding: f32,
        channel: u32,
    },
    TrimUv {
        rect: [f32; 4],
        channel: u32,
    },
    SetColors {
        rgba: [f32; 4],
    },
    SculptStroke {
        brush: SculptBrushKind,
        stroke: Vec<[f32; 3]>,
        radius: f32,
        strength: f32,
        #[serde(default)]
        delta: Option<[f32; 3]>,
        #[serde(default)]
        falloff: SculptFalloff,
        #[serde(default)]
        symmetry: Option<SculptSymmetry>,
    },
    SculptNoise {
        noise_kind: SculptNoiseKind,
        amplitude: f32,
        frequency: f32,
        octaves: u32,
        lacunarity: f32,
        gain: f32,
        seed: u32,
        #[serde(default)]
        symmetry: Option<SculptSymmetry>,
        #[serde(default)]
        center: Option<[f32; 3]>,
        #[serde(default)]
        radius: Option<f32>,
    },
    SubdivideLevels {
        levels: u32,
    },
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum GameOperation {
    PrismaticFillet {
        edges: Vec<EdgeId>,
        width: f32,
        segments: u32,
    },
    QuadBridge {
        first: BoundarySelector,
        second: BoundarySelector,
        segments: u32,
        twist: u32,
        material: u32,
    },
    GridFill {
        boundary: BoundarySelector,
        columns: u32,
        rows: u32,
        material: u32,
    },
    StitchMesh {
        operand: Box<PolyMesh>,
        tolerance: f32,
    },
    Create {
        surface: Surface,
        origin: [f32; 3],
        material: u32,
    },
    Edit {
        faces: Vec<FaceId>,
        edit: Edit,
    },
    BridgeLoops {
        first: Vec<VertexId>,
        second: Vec<VertexId>,
        material: u32,
    },
    LoadMesh {
        mesh: Box<PolyMesh>,
        replace: bool,
        #[serde(default)]
        allow_self_intersections: bool,
    },
    RepairMesh {
        options: crate::import::RepairOptions,
    },
}
/// Select the boundary whose centroid is nearest this point. Ties use topology order.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BoundarySelector {
    pub near: [f32; 3],
    pub max_distance: f32,
}
fn unit(v: [f64; 3]) -> Result<[f64; 3], ModelError> {
    let n = dot(v, v).sqrt();
    if !n.is_finite() || n <= 1e-20 {
        return Err(invalid("zero or nonfinite direction"));
    }
    Ok(v.map(|x| x / n))
}
fn normal(m: &PolyMesh, f: &PolyFace) -> Result<[f64; 3], ModelError> {
    let mut n = [0.; 3];
    for t in face_triangles(m, f)? {
        let a = m.vertices[&f.vertices[t[0]]];
        let c = cross(
            sub(m.vertices[&f.vertices[t[1]]], a),
            sub(m.vertices[&f.vertices[t[2]]], a),
        );
        for k in 0..3 {
            n[k] += c[k];
        }
    }
    unit(n)
}
fn vertices(m: &PolyMesh, fs: &[FaceId]) -> Result<BTreeSet<VertexId>, ModelError> {
    if fs.is_empty() || fs.len() > 32768 || fs.iter().collect::<BTreeSet<_>>().len() != fs.len() {
        return Err(invalid("select 1..32768 unique faces"));
    }
    let mut vs = BTreeSet::new();
    for f in fs {
        vs.extend(
            m.faces
                .get(f)
                .ok_or_else(|| invalid("unknown selected face"))?
                .vertices
                .iter()
                .copied(),
        );
    }
    Ok(vs)
}
pub(crate) fn counts(m: &PolyMesh) -> Result<BTreeMap<[VertexId; 2], usize>, ModelError> {
    let mut out = BTreeMap::new();
    for f in m.faces.values() {
        for (i, j) in f.boundary_corner_pairs()? {
            *out.entry(key([f.vertices[i], f.vertices[j]])).or_insert(0) += 1;
        }
    }
    Ok(out)
}
fn mark_seams(source: &PolyMesh, m: &mut PolyMesh) -> Result<(), ModelError> {
    let mut touched = BTreeSet::new();
    for (&id, f) in &m.faces {
        if source.faces.get(&id) != Some(f)
            || source.game_attributes.uv1.get(&id) != m.game_attributes.uv1.get(&id)
        {
            for (i, j) in f.boundary_corner_pairs()? {
                touched.insert(key([f.vertices[i], f.vertices[j]]));
            }
        }
    }
    let mut charts = BTreeMap::new();
    let mut seams = BTreeSet::new();
    for (&id, f) in &m.faces {
        for (i, j) in f.boundary_corner_pairs()? {
            let pair = key([f.vertices[i], f.vertices[j]]);
            let uv = if pair[0] == f.vertices[i] {
                [f.corner_uvs[i], f.corner_uvs[j]]
            } else {
                [f.corner_uvs[j], f.corner_uvs[i]]
            };
            let secondary = m.game_attributes.uv1.get(&id).map(|v| {
                if pair[0] == f.vertices[i] {
                    [v[i], v[j]]
                } else {
                    [v[j], v[i]]
                }
            });
            let chart = (uv, secondary);
            if charts.insert(pair, chart).is_some_and(|old| old != chart) {
                seams.insert(pair);
            }
        }
    }
    for e in m.edges.values_mut() {
        if touched.contains(&key(e.vertices)) && seams.contains(&key(e.vertices)) {
            e.seam = true;
        }
    }
    Ok(())
}
pub fn plan(source: &PolyMesh, op: &GameOperation) -> Result<OperationPlan, ModelError> {
    if matches!(
        op,
        GameOperation::LoadMesh {
            allow_self_intersections: true,
            ..
        }
    ) {
        validate_topology(source)?;
    } else {
        validate(source)?;
    }
    if !matches!(
        op,
        GameOperation::LoadMesh { .. } | GameOperation::RepairMesh { .. }
    ) && (source.vertices.len() > 32768 || source.faces.len() > 32768)
    {
        return Err(unsupported(
            "game operation source budget is 32768 vertices/faces",
        ));
    }
    let mut m = source.clone();
    let mut roles = BTreeMap::new();
    let mut ancestry = BTreeMap::new();
    let mut vertex_roles = BTreeMap::new();
    match op {
        GameOperation::PrismaticFillet {
            edges,
            width,
            segments,
        } => {
            roles = prism_fillet::apply(&mut m, edges, *width, *segments, &mut ancestry)?;
        }
        GameOperation::QuadBridge {
            first,
            second,
            segments,
            twist,
            material,
        } => {
            roles.insert(
                "bridge".into(),
                quad::bridge(&mut m, first, second, *segments, *twist, *material)?,
            );
        }
        GameOperation::GridFill {
            boundary,
            columns,
            rows,
            material,
        } => {
            roles.insert(
                "fill".into(),
                quad::fill(&mut m, boundary, *columns, *rows, *material)?,
            );
        }
        GameOperation::StitchMesh { operand, tolerance } => {
            let joined = edit::stitch(&mut m, operand, *tolerance)?;
            roles.insert("joined".into(), joined);
            roles.insert("faces".into(), m.faces.keys().copied().collect());
        }
        GameOperation::Create {
            surface,
            origin,
            material,
        } => {
            (roles, vertex_roles) = build::create(&mut m, surface, *origin, *material)?;
        }
        GameOperation::Edit { faces, edit } => {
            vertices(&m, faces)?;
            roles = edit::apply(&mut m, faces, edit, &mut ancestry)?;
        }
        GameOperation::BridgeLoops {
            first,
            second,
            material,
        } => {
            let fs = edit::bridge(&mut m, first, second, *material)?;
            roles.insert("bridge".into(), fs);
        }
        GameOperation::LoadMesh {
            mesh,
            replace,
            allow_self_intersections: _,
        } => {
            if *replace {
                m = (**mesh).clone();
                roles.insert("imported".into(), m.faces.keys().copied().collect());
            } else {
                let mut v_map = BTreeMap::new();
                for (&old_v, &pos) in &mesh.vertices {
                    let new_v = add_vertex(&mut m, pos)?;
                    v_map.insert(old_v, new_v);
                }
                let mut imported_faces = Vec::with_capacity(mesh.faces.len());
                for (&old_f, face) in &mesh.faces {
                    let new_f = FaceId(alloc(&mut m)?);
                    let mut cloned = face.clone();
                    cloned.vertices = face
                        .vertices
                        .iter()
                        .map(|v| {
                            v_map.get(v).copied().ok_or_else(|| {
                                invalid("loaded mesh face references missing vertex")
                            })
                        })
                        .collect::<Result<Vec<_>, _>>()?;
                    m.faces.insert(new_f, cloned);
                    imported_faces.push(new_f);
                    if let Some(colors) = mesh.game_attributes.colors.get(&old_f) {
                        m.game_attributes.colors.insert(new_f, colors.clone());
                    }
                    if let Some(uv1) = mesh.game_attributes.uv1.get(&old_f) {
                        m.game_attributes.uv1.insert(new_f, uv1.clone());
                    }
                }
                for edge in mesh.edges.values() {
                    if let (Some(&a), Some(&b)) =
                        (v_map.get(&edge.vertices[0]), v_map.get(&edge.vertices[1]))
                    {
                        let new_e = EdgeId(alloc(&mut m)?);
                        m.edges.insert(
                            new_e,
                            PolyEdge {
                                vertices: key([a, b]),
                                seam: edge.seam,
                                crease: edge.crease,
                            },
                        );
                    }
                }
                roles.insert("imported".into(), imported_faces);
            }
        }
        GameOperation::RepairMesh { options } => {
            let report = crate::import::repair_mesh(source, options)?;
            m = report.mesh;
            roles.insert("repaired".into(), m.faces.keys().copied().collect());
            if !report.filled_face_ids.is_empty() {
                roles.insert("filled".into(), report.filled_face_ids);
            }
        }
    }
    rebuild_edges(&mut m)?;
    if !matches!(
        op,
        GameOperation::LoadMesh { .. }
            | GameOperation::RepairMesh { .. }
            | GameOperation::Edit {
                edit: Edit::StraightenPlanarUv { .. }
                    | Edit::UnfoldUvStrip { .. }
                    | Edit::SmartUnwrapPack { .. }
                    | Edit::SubdivideLevels { .. },
                ..
            }
    ) {
        mark_seams(source, &mut m)?;
    }
    if matches!(
        op,
        GameOperation::LoadMesh {
            allow_self_intersections: true,
            ..
        }
    ) {
        validate_topology(&m)?;
    } else {
        validate(&m)?;
    }
    let mut p = explicit_plan(source, m, roles)?;
    if matches!(
        op,
        GameOperation::LoadMesh {
            allow_self_intersections: true,
            ..
        }
    ) {
        p.allow_self_intersections = true;
    }
    p.vertex_roles.extend(vertex_roles);
    if matches!(
        op,
        GameOperation::Create {
            surface: Surface::Heightfield { .. },
            ..
        }
    ) {
        let mut border = BTreeSet::new();
        for name in ["south", "north", "west", "east"] {
            let vertices: BTreeSet<_> = p.vertex_roles[name].iter().copied().collect();
            let edges: Vec<_> = p
                .topology
                .edges
                .iter()
                .filter(|(_, e)| e.vertices.iter().all(|v| vertices.contains(v)))
                .map(|(&id, _)| id)
                .collect();
            border.extend(edges.iter().copied());
            p.edge_roles.insert(name.into(), edges);
        }
        p.edge_roles
            .insert("border".into(), border.into_iter().collect());
    }
    if matches!(
        op,
        GameOperation::Create {
            surface: Surface::SphericalCap { .. },
            ..
        }
    ) {
        let rim: BTreeSet<_> = p.vertex_roles["rim"].iter().copied().collect();
        p.edge_roles.insert(
            "rim".into(),
            p.topology
                .edges
                .iter()
                .filter(|(_, edge)| edge.vertices.iter().all(|v| rim.contains(v)))
                .map(|(&id, _)| id)
                .collect(),
        );
    }
    p.provenance.extend(
        ancestry
            .into_iter()
            .filter(|(id, _)| p.topology.faces.contains_key(id)),
    );
    if let GameOperation::Edit { faces, edit } = op {
        let role = match edit {
            Edit::MirrorWeld { .. } => Some("mirrored"),
            Edit::Solidify { .. } => Some("back"),
            _ => None,
        };
        if let Some(role) = role {
            for (&new, &old) in p.output_roles[role].iter().zip(faces) {
                p.provenance.insert(new, vec![old]);
            }
        }
        if let Edit::MirrorWeld {
            origin,
            normal,
            tolerance,
        } = edit
        {
            let n = unit(normal.map(f64::from))?;
            let selected = vertices(source, faces)?;
            let center = selected
                .into_iter()
                .filter(|v| dot(sub(source.vertices[v], *origin), n).abs() <= f64::from(*tolerance))
                .collect();
            p.vertex_roles.insert("centerline".into(), center);
        }
    }
    Ok(p)
}
pub(crate) fn explicit_plan(
    source: &PolyMesh,
    m: PolyMesh,
    roles: BTreeMap<String, Vec<FaceId>>,
) -> Result<OperationPlan, ModelError> {
    let count = counts(&m)?;
    let mut focus = BTreeSet::new();
    for id in roles.values().flatten() {
        let f = m
            .faces
            .get(id)
            .ok_or_else(|| invalid("output role references missing face"))?;
        for (i, j) in f.boundary_corner_pairs()? {
            focus.insert(key([f.vertices[i], f.vertices[j]]));
        }
    }
    let edges = m
        .edges
        .iter()
        .filter(|(_, e)| count[&key(e.vertices)] == 1 && focus.contains(&key(e.vertices)))
        .map(|(&id, _)| id)
        .collect();
    let boundary = m
        .edges
        .values()
        .filter(|e| count[&key(e.vertices)] == 1 && focus.contains(&key(e.vertices)))
        .flat_map(|e| e.vertices)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let positions = m
        .vertices
        .iter()
        .map(|(&vertex, &offset)| PositionRecipe {
            vertex,
            terms: vec![],
            matrix: IDENTITY,
            offset,
        })
        .collect();
    let faces = m
        .faces
        .iter()
        .map(|(&face, f)| FaceRecipe {
            face,
            material: f.material,
            construction: FaceConstruction::Corners,
            corners: f
                .vertices
                .iter()
                .zip(&f.corner_uvs)
                .map(|(&vertex, &uv)| CornerRecipe::Explicit { vertex, uv })
                .collect(),
        })
        .collect();
    let provenance = m
        .faces
        .keys()
        .map(|&f| {
            (
                f,
                if source.faces.contains_key(&f) {
                    vec![f]
                } else {
                    vec![]
                },
            )
        })
        .collect();
    let created = m
        .vertices
        .keys()
        .filter(|v| !source.vertices.contains_key(v))
        .copied()
        .collect();
    Ok(OperationPlan {
        source: source.clone(),
        topology: m,
        positions,
        literal_positions: false,
        allow_self_intersections: false,
        faces,
        output_roles: roles,
        vertex_roles: BTreeMap::from([("created".into(), created), ("border".into(), boundary)]),
        edge_roles: BTreeMap::from([("boundary".into(), edges)]),
        provenance,
    })
}
