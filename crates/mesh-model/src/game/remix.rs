//! One-Command Asset Ingest & Game-Ready Remix Pipeline (`remix_mesh`).
//!
//! Turns any imported high-poly, scan, or authored [`PolyMesh`] into a validated,
//! engine-ready game asset in a single deterministic pass:
//!
//! 1. Optional **Voxel Mesh-to-SDF Shrinkwrap Repair** (`voxel_remesh_mesh`) for dirty,
//!    open, or non-manifold scans.
//! 2. Optional **QEM Decimation** (`lod_chain_with_options`) and/or **Quad-Dominant
//!    4-RoSy Retopology** (`quad_retopo_mesh`).
//! 3. **UV Unwrapping & Packing** (`Lscm`, `Smart`, or `Preserve`).
//! 4. **High-to-Low PBR Baking** (normal, AO, curvature, height, thickness) via CPU
//!    `bake_extended_maps` or caller-supplied GPU prebaked textures (e.g.
//!    `mesh_gpu::high_to_low_gpu::GpuHighToLowBaker`).
//! 5. Optional **Volumetric Voxel-Heat Auto-Rigging** (`auto_bind_voxel_heat`).
//! 6. **LOD Chain Generation** (skin-preserving `simplify_skinned_mesh` when rigged,
//!    otherwise QEM `lod_chain_with_options` + error assessment).
//! 7. Optional **VHACD Convex Decomposition Colliders** (`decompose_convex_vhacd`).
//! 8. **Packaging**: deterministic `MOLDPAK1` binary archive (with optional KTX2 BC7
//!    or BC1/BC4/BC5 texture compression) + validated engine-ready **GLB** binary.
//!
//! Pure safe Rust (`#![forbid(unsafe_code)]`), deterministic (`BTreeMap`/`BTreeSet`),
//! zero external crates, and `wasm32-unknown-unknown` compatible.

use super::bake::{ExtendedBakeOptions, ExtendedBakedMaps, HighPolySource, bake_extended_maps};
use super::derived::{
    LodAssessmentOptions, LodMethod, LodOptions, assess_lods, lod_chain_with_options,
    simplify_skinned_mesh,
};
use super::export::{
    AssetBundle, BundleCollider, BundleLod, EmbeddedTextures, Material, Options as ExportOptions,
    TextureReference, glb_bundle,
};
use super::quad_retopo::{QuadRetopoOptions, quad_retopo_mesh};
use super::uv::lscm::{LscmUnwrapOptions, unwrap_lscm_and_pack_all};
use super::uv::{SmartUvOptions, smart_unwrap_and_pack};
use super::voxel_remesh::{VoxelRemeshOptions, voxel_remesh_mesh};
use crate::character_skin::{
    self, CharacterSkin, RigPreset, VoxelHeatBindOptions, auto_bind_voxel_heat, preset_bones,
};
use crate::collision::{FittedCollisionPart, VhacdOptions, decompose_convex_vhacd};
use crate::moldpack::{MoldPackBuilder, pack_asset_from_mesh};
use crate::{FaceId, FaceShading, ModelError, PolyMesh, invalid, validate};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// UV unwrapping strategy applied during [`remix_mesh`].
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum RemixUvMode {
    /// Seam-aware sparse Conjugate-Gradient LSCM + multi-angle raster chart packing.
    #[default]
    Lscm,
    /// Angle-based smart island unwrap + shelf/rect packing.
    Smart,
    /// Keep existing mesh UV0 coordinates untouched (requires valid non-degenerate UV0 for baking).
    Preserve,
}

/// GPU block texture compression mode applied to `MOLDPAK1` outputs in [`remix_mesh`].
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum RemixTextureCompression {
    /// Keep uncompressed PNG textures only (no `MOLDPAK_FLAG_COMPRESSED_TEXTURES` section).
    None,
    /// Compress albedo/MR as KTX2 BC1, normals as BC5, AO/single-channel as BC4.
    Ktx2Bc1,
    /// Compress albedo/MR as KTX2 BC7, normals as BC5, AO/single-channel as BC4.
    #[default]
    Ktx2Bc7,
}

/// Configuration for [`remix_mesh`], [`prepare_remix_low_poly`], and [`finalize_remix_asset`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct RemixOptions {
    /// Asset name embedded into `MOLDPAK1` and GLB bundle nodes (1..=128 chars).
    pub asset_name: String,
    /// Optional voxel shrinkwrap repair resolution (`12..=128`) for dirty/open/non-manifold scans.
    pub repair_voxel_resolution: Option<usize>,
    /// Optional target triangle budget for LOD0 simplification (`>= 12`).
    pub target_triangles: Option<usize>,
    /// When `true`, runs 4-RoSy cross-field quad-dominant retopology on LOD0 after simplification.
    pub quad_retopo: bool,
    /// UV0 unwrapping strategy (`lscm`, `smart`, or `preserve`).
    pub uv_mode: RemixUvMode,
    /// Bake high-to-low PBR maps (normal, AO, curvature, height, thickness) onto LOD0 UV0.
    pub bake_maps: bool,
    /// Square bake resolution in pixels (`64..=4096`, default `256`).
    pub bake_resolution: u32,
    /// Hemisphere AO ray count per texel (`4..=64`, default `16`).
    pub bake_ao_samples: u32,
    /// Optional automatic skeleton + volumetric voxel-heat skin binding preset.
    pub auto_rig_preset: Option<RigPreset>,
    /// Strictly decreasing LOD reduction ratios in `(0.05, 0.99)`, e.g. `[0.5, 0.25]`.
    pub lod_ratios: Vec<f64>,
    /// When `true`, fits clipped-mesh volumetric VHACD convex collision hulls to LOD0.
    pub build_vhacd_colliders: bool,
    /// GPU block texture compression mode for the emitted `MOLDPAK1` archive.
    pub texture_compression: RemixTextureCompression,
    /// Default base color `[r, g, b, a]` when no source albedo texture/color is present.
    pub base_color: [f32; 4],
}

impl Default for RemixOptions {
    fn default() -> Self {
        Self {
            asset_name: "remixed_asset".into(),
            repair_voxel_resolution: None,
            target_triangles: None,
            quad_retopo: false,
            uv_mode: RemixUvMode::Lscm,
            bake_maps: true,
            bake_resolution: 256,
            bake_ao_samples: 16,
            auto_rig_preset: None,
            lod_ratios: Vec::new(),
            build_vhacd_colliders: false,
            texture_compression: RemixTextureCompression::Ktx2Bc7,
            base_color: [0.78, 0.78, 0.80, 1.0],
        }
    }
}

/// Generated LOD level with geometric error metrics and optional matching character skin.
#[derive(Clone, Debug, PartialEq)]
pub struct LodEntry {
    pub level: usize,
    pub mesh: PolyMesh,
    pub skin: Option<CharacterSkin>,
    pub triangle_count: usize,
    pub max_distance_error: f32,
    pub max_normal_error_deg: f32,
}

/// Pre-baked PNG map bundle injected by external GPU bakers (such as `mesh_gpu::GpuHighToLowBaker`).
#[derive(Clone, Debug, PartialEq)]
pub struct PrebakedRemixTextures {
    pub resolution: u32,
    pub normal_png: Option<Vec<u8>>,
    pub ao_png: Option<Vec<u8>>,
    pub curvature_png: Option<Vec<u8>>,
    pub height_png: Option<Vec<u8>>,
    pub thickness_png: Option<Vec<u8>>,
    pub coverage: f32,
    pub mean_ao: f32,
    pub hit_rate: f32,
}

/// Intermediate prepared LOD0 mesh emitted by [`prepare_remix_low_poly`] prior to high-to-low baking.
#[derive(Clone, Debug, PartialEq)]
pub struct PreparedRemixMesh {
    pub low_poly: PolyMesh,
    pub input_vertices: usize,
    pub input_triangles: usize,
    pub repaired_via_voxel: bool,
    pub quad_retopo_applied: bool,
    pub quad_ratio: f64,
    pub uv_coverage: f32,
    pub stages: Vec<String>,
}

/// Deterministic structured report summarizing every stage of [`remix_mesh`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct RemixReport {
    pub asset_name: String,
    pub input_vertices: usize,
    pub input_triangles: usize,
    pub output_vertices: usize,
    pub output_faces: usize,
    pub output_triangles: usize,
    pub repaired_via_voxel: bool,
    pub quad_retopo_applied: bool,
    pub quad_ratio: f64,
    pub uv_mode: RemixUvMode,
    pub uv_coverage: f32,
    pub baked_maps_count: usize,
    pub bake_resolution: u32,
    pub bake_hit_rate: f32,
    pub bake_mean_ao: f32,
    pub rig_bone_count: usize,
    pub lod_triangle_counts: Vec<usize>,
    pub collider_count: usize,
    pub texture_compression: RemixTextureCompression,
    pub compressed_texture_count: usize,
    pub raw_vram_bytes: u64,
    pub compressed_vram_bytes: u64,
    pub vram_compression_ratio: f64,
    pub moldpack_bytes_len: usize,
    pub glb_bytes_len: usize,
    pub stages: Vec<String>,
}

/// Complete game-ready asset output produced by [`remix_mesh`].
#[derive(Clone, Debug, PartialEq)]
pub struct RemixedAsset {
    pub mesh: PolyMesh,
    pub skin: Option<CharacterSkin>,
    pub lods: Vec<LodEntry>,
    pub colliders: Vec<FittedCollisionPart>,
    pub materials: BTreeMap<u32, Material>,
    pub embedded_textures: EmbeddedTextures,
    pub baked_maps: Option<ExtendedBakedMaps>,
    pub moldpack_bytes: Vec<u8>,
    pub glb_bytes: Vec<u8>,
    pub report: RemixReport,
}

fn count_mesh_triangles(mesh: &PolyMesh) -> usize {
    mesh.faces
        .values()
        .map(|f| f.vertices.len().saturating_sub(2) + 2 * f.hole_starts.len())
        .sum()
}

fn validate_options(options: &RemixOptions) -> Result<(), ModelError> {
    if options.asset_name.is_empty()
        || options.asset_name.chars().count() > 128
        || options.asset_name.chars().any(char::is_control)
    {
        return Err(invalid(
            "remix asset_name must be 1..=128 non-control characters",
        ));
    }
    if let Some(res) = options.repair_voxel_resolution
        && !(12..=128).contains(&res)
    {
        return Err(invalid("remix repair_voxel_resolution must be in 12..=128"));
    }
    if let Some(target) = options.target_triangles
        && target < 12
    {
        return Err(invalid("remix target_triangles must be >= 12"));
    }
    if options.bake_maps {
        if !(64..=super::MAX_BAKE_SIZE).contains(&options.bake_resolution) {
            return Err(invalid(format!(
                "remix bake_resolution must be in 64..={}",
                super::MAX_BAKE_SIZE
            )));
        }
        if !(4..=64).contains(&options.bake_ao_samples) {
            return Err(invalid("remix bake_ao_samples must be in 4..=64"));
        }
    }
    if options.lod_ratios.len() > 8 {
        return Err(invalid("remix lod_ratios supports at most 8 LOD levels"));
    }
    for (idx, &ratio) in options.lod_ratios.iter().enumerate() {
        if !ratio.is_finite() || ratio <= 0.05 || ratio >= 0.99 {
            return Err(invalid("remix lod_ratios entries must be in (0.05, 0.99)"));
        }
        if idx > 0 && ratio >= options.lod_ratios[idx - 1] {
            return Err(invalid("remix lod_ratios must be strictly decreasing"));
        }
    }
    Ok(())
}

fn sanitize_prefix(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' {
            out.push(ch.to_ascii_lowercase());
        } else {
            out.push('_');
        }
    }
    let trimmed = out.trim_matches('_');
    if trimmed.is_empty() {
        "remixed".into()
    } else {
        trimmed.to_owned()
    }
}

fn simplify_any_size_qem(
    mesh: &PolyMesh,
    target_tris: usize,
    preserve_seams: bool,
) -> Result<PolyMesh, ModelError> {
    if mesh.vertices.len() <= 512 && mesh.faces.len() <= 600 {
        let lod_opts = LodOptions {
            method: LodMethod::Qem,
            ..LodOptions::default()
        };
        let chain = lod_chain_with_options(mesh, &[target_tris], 1.0e6, &lod_opts)?;
        if let Some(first) = chain.into_iter().next() {
            return Ok(first.lod.mesh);
        }
        return Ok(mesh.clone());
    }

    // For meshes exceeding the legacy 2048v/4096f derived-LOD budget (e.g., voxel shrinkwrap
    // repairs and high-poly scans), use the unbounded Garland-Heckbert QEM simplifier with a
    // single identity root bone and discard the dummy skin afterward.
    let root_bone = character_skin::Bone {
        name: "root".into(),
        parent: None,
        rest_local: crate::assembly::Frame::default(),
    };
    let weights = vec![
        vec![character_skin::Influence {
            bone: 0,
            weight: 1.0,
        }];
        mesh.vertices.len()
    ];
    let dummy_skin = character_skin::bind(mesh, 1, vec![root_bone], weights)?;
    let (simplified, _) = simplify_skinned_mesh(mesh, &dummy_skin, target_tris, preserve_seams)?;
    Ok(simplified)
}

/// Runs stages 1–3 of the remix pipeline (optional voxel shrinkwrap repair, QEM decimation /
/// quad retopology, and UV0 unwrapping) to produce a clean, validated LOD0 mesh ready for
/// CPU or GPU high-to-low baking.
pub fn prepare_remix_low_poly(
    high_poly: &PolyMesh,
    options: &RemixOptions,
) -> Result<PreparedRemixMesh, ModelError> {
    validate_options(options)?;
    if high_poly.faces.is_empty() || high_poly.vertices.is_empty() {
        return Err(invalid("remix_mesh requires a non-empty input mesh"));
    }

    let input_vertices = high_poly.vertices.len();
    let input_triangles = count_mesh_triangles(high_poly);
    let mut stages = Vec::new();

    // Stage 1: Optional watertight voxel shrinkwrap repair.
    let mut repaired_via_voxel = false;
    let mut work = if let Some(vox_res) = options.repair_voxel_resolution {
        let vox = voxel_remesh_mesh(
            high_poly,
            &VoxelRemeshOptions {
                resolution: vox_res,
                ..VoxelRemeshOptions::default()
            },
        )?;
        repaired_via_voxel = true;
        stages.push(format!(
            "voxel_repair(res={vox_res}, tris={})",
            vox.triangle_count
        ));
        vox.mesh
    } else {
        validate(high_poly)?;
        high_poly.clone()
    };

    // Stage 2a: Optional QEM simplification to target triangle budget.
    if let Some(target_tris) = options.target_triangles {
        let cur_tris = count_mesh_triangles(&work);
        if target_tris < cur_tris {
            let simplified = simplify_any_size_qem(&work, target_tris, false)?;
            let after = count_mesh_triangles(&simplified);
            stages.push(format!("qem_simplify({cur_tris}->{after})"));
            work = simplified;
        }
    }

    // Stage 2b: Optional 4-RoSy cross-field quad-dominant retopology.
    let mut quad_retopo_applied = false;
    let quad_ratio = if options.quad_retopo {
        let retopo = quad_retopo_mesh(&work, &QuadRetopoOptions::default())?;
        quad_retopo_applied = true;
        stages.push(format!(
            "quad_retopo(quads={}, ratio={:.2})",
            retopo.quad_count, retopo.quad_ratio
        ));
        work = retopo.mesh;
        retopo.quad_ratio
    } else {
        let total_f = work.faces.len().max(1);
        let quads = work
            .faces
            .values()
            .filter(|f| f.vertices.len() == 4)
            .count();
        quads as f64 / total_f as f64
    };

    // Normalize material slots to 0 and enable smooth shading for clean normal-map baking.
    for face in work.faces.values_mut() {
        face.material = 0;
        face.shading = FaceShading::Smooth;
    }

    // Stage 3: UV0 unwrap & pack.
    let uv_coverage = match options.uv_mode {
        RemixUvMode::Lscm => {
            let lscm_opts = LscmUnwrapOptions {
                texture_size: options.bake_resolution.max(256),
                ..LscmUnwrapOptions::default()
            };
            match unwrap_lscm_and_pack_all(&mut work, &lscm_opts) {
                Ok(rep) => {
                    stages.push(format!(
                        "uv_lscm(charts={}, util={:.2})",
                        rep.chart_count, rep.utilization
                    ));
                    rep.utilization
                }
                Err(_) => {
                    // Deterministic fallback to smart angle-based unwrap if LSCM encounters
                    // degenerate micro-charts on extreme voxel outputs.
                    let all_faces: Vec<FaceId> = work.faces.keys().copied().collect();
                    let rep = smart_unwrap_and_pack(
                        &mut work,
                        &all_faces,
                        &SmartUvOptions {
                            texture_size: options.bake_resolution.max(256),
                            ..SmartUvOptions::default()
                        },
                    )?;
                    stages.push(format!(
                        "uv_smart_fallback(charts={}, util={:.2})",
                        rep.chart_count, rep.utilization
                    ));
                    rep.utilization
                }
            }
        }
        RemixUvMode::Smart => {
            let all_faces: Vec<FaceId> = work.faces.keys().copied().collect();
            let rep = smart_unwrap_and_pack(
                &mut work,
                &all_faces,
                &SmartUvOptions {
                    texture_size: options.bake_resolution.max(256),
                    ..SmartUvOptions::default()
                },
            )?;
            stages.push(format!(
                "uv_smart(charts={}, util={:.2})",
                rep.chart_count, rep.utilization
            ));
            rep.utilization
        }
        RemixUvMode::Preserve => {
            let has_uvs = work.faces.values().any(|f| {
                f.corner_uvs
                    .iter()
                    .any(|uv| uv[0].abs() > 1e-6 || uv[1].abs() > 1e-6)
            });
            stages.push("uv_preserve".into());
            if has_uvs { 1.0 } else { 0.0 }
        }
    };

    validate(&work)?;
    Ok(PreparedRemixMesh {
        low_poly: work,
        input_vertices,
        input_triangles,
        repaired_via_voxel,
        quad_retopo_applied,
        quad_ratio,
        uv_coverage,
        stages,
    })
}

/// Runs stages 4–8 of the remix pipeline (baking, auto-rigging, LOD chain, VHACD colliders,
/// KTX2 BC7/BC1 `MOLDPAK1` archiving, and GLB export).
///
/// When `prebaked` is `Some(...)`, uses the externally baked PNG maps (for example from
/// `mesh_gpu::high_to_low_gpu::GpuHighToLowBaker`) instead of running CPU `bake_extended_maps`.
pub fn finalize_remix_asset(
    high_poly: &PolyMesh,
    prepared: PreparedRemixMesh,
    options: &RemixOptions,
    prebaked: Option<PrebakedRemixTextures>,
) -> Result<RemixedAsset, ModelError> {
    let low_poly = prepared.low_poly;
    let mut stages = prepared.stages;
    let prefix = sanitize_prefix(&options.asset_name);

    let mut embedded_textures = EmbeddedTextures::new();
    let mut materials = BTreeMap::new();
    let mut mat = Material {
        name: Some(options.asset_name.clone()),
        base_color: options.base_color,
        metallic: 0.0,
        roughness: 0.65,
        ..Material::default()
    };

    // Stage 4: High-to-low PBR map baking (prebaked GPU or CPU bake_extended_maps).
    let mut baked_maps: Option<ExtendedBakedMaps> = None;
    let mut baked_maps_count = 0usize;
    let mut bake_resolution = 0u32;
    let mut bake_hit_rate = 0.0_f32;
    let mut bake_mean_ao = 1.0_f32;
    let mut uv_coverage = prepared.uv_coverage;

    if let Some(gpu_maps) = prebaked {
        bake_resolution = gpu_maps.resolution;
        bake_hit_rate = gpu_maps.hit_rate;
        bake_mean_ao = gpu_maps.mean_ao;
        if gpu_maps.coverage > 0.0 {
            uv_coverage = gpu_maps.coverage;
        }
        if let Some(normal_png) = gpu_maps.normal_png {
            let uri = format!("{prefix}_normal.png");
            embedded_textures.insert(uri.clone(), normal_png);
            mat.normal_texture = Some(TextureReference { uri, tex_coord: 0 });
            mat.normal_scale = Some(1.0);
            baked_maps_count += 1;
        }
        if let Some(ao_png) = gpu_maps.ao_png {
            let uri = format!("{prefix}_ao.png");
            embedded_textures.insert(uri.clone(), ao_png);
            mat.occlusion_texture = Some(TextureReference { uri, tex_coord: 0 });
            mat.occlusion_strength = Some(1.0);
            baked_maps_count += 1;
        }
        if let Some(curv_png) = gpu_maps.curvature_png {
            embedded_textures.insert(format!("{prefix}_curvature.png"), curv_png);
            baked_maps_count += 1;
        }
        if let Some(height_png) = gpu_maps.height_png {
            embedded_textures.insert(format!("{prefix}_height.png"), height_png);
            baked_maps_count += 1;
        }
        if let Some(thick_png) = gpu_maps.thickness_png {
            embedded_textures.insert(format!("{prefix}_thickness.png"), thick_png);
            baked_maps_count += 1;
        }
        stages.push(format!(
            "bake_gpu(res={bake_resolution}, maps={baked_maps_count})"
        ));
    } else if options.bake_maps {
        let ext_opts = ExtendedBakeOptions {
            resolution: options.bake_resolution,
            ssaa_2x2: false,
            ao_samples: options.bake_ao_samples,
            bake_normal: true,
            bake_ao: true,
            bake_curvature: true,
            bake_height: true,
            bake_thickness: true,
            bake_bent_normal: false,
            bake_color_id: false,
            transfer_albedo: true,
            transfer_metallic_roughness: false,
            transfer_emissive: false,
            ..ExtendedBakeOptions::default()
        };
        let ext = bake_extended_maps(&low_poly, HighPolySource::Mesh(high_poly), None, &ext_opts)?;
        bake_resolution = ext.resolution;
        bake_hit_rate = ext.hit_rate;
        bake_mean_ao = ext.mean_ao;
        if ext.coverage > 0.0 {
            uv_coverage = ext.coverage;
        }
        if let Some(ref albedo_png) = ext.albedo_png {
            let uri = format!("{prefix}_albedo.png");
            embedded_textures.insert(uri.clone(), albedo_png.clone());
            mat.base_color_texture = Some(TextureReference { uri, tex_coord: 0 });
            mat.base_color = [1.0, 1.0, 1.0, 1.0];
            baked_maps_count += 1;
        }
        if let Some(ref normal_png) = ext.normal_png {
            let uri = format!("{prefix}_normal.png");
            embedded_textures.insert(uri.clone(), normal_png.clone());
            mat.normal_texture = Some(TextureReference { uri, tex_coord: 0 });
            mat.normal_scale = Some(1.0);
            baked_maps_count += 1;
        }
        if let Some(ref ao_png) = ext.ao_png {
            let uri = format!("{prefix}_ao.png");
            embedded_textures.insert(uri.clone(), ao_png.clone());
            mat.occlusion_texture = Some(TextureReference { uri, tex_coord: 0 });
            mat.occlusion_strength = Some(1.0);
            baked_maps_count += 1;
        }
        if let Some(ref curv_png) = ext.curvature_png {
            embedded_textures.insert(format!("{prefix}_curvature.png"), curv_png.clone());
            baked_maps_count += 1;
        }
        if let Some(ref height_png) = ext.height_png {
            embedded_textures.insert(format!("{prefix}_height.png"), height_png.clone());
            baked_maps_count += 1;
        }
        if let Some(ref thick_png) = ext.thickness_png {
            embedded_textures.insert(format!("{prefix}_thickness.png"), thick_png.clone());
            baked_maps_count += 1;
        }
        stages.push(format!(
            "bake_cpu(res={bake_resolution}, maps={baked_maps_count}, hit_rate={bake_hit_rate:.2})"
        ));
        baked_maps = Some(ext);
    }

    materials.insert(0, mat);

    // Stage 5: Optional volumetric voxel-heat auto-rigging.
    let skin = if let Some(preset) = options.auto_rig_preset {
        let bones = preset_bones(&low_poly, preset, None)?;
        let bone_count = bones.len();
        let placeholder_weights = vec![
            vec![character_skin::Influence {
                bone: 0,
                weight: 1.0,
            }];
            low_poly.vertices.len()
        ];
        let skeleton = character_skin::bind(&low_poly, 1, bones, placeholder_weights)?;
        let bound = auto_bind_voxel_heat(&low_poly, &skeleton, &VoxelHeatBindOptions::default())?;
        character_skin::validate(&low_poly, bound.binding.source_revision, &bound)?;
        stages.push(format!("auto_rig_voxel_heat(bones={bone_count})"));
        Some(bound)
    } else {
        None
    };

    // Stage 6: LOD chain generation (skin-preserving when rigged).
    let lod0_tris = count_mesh_triangles(&low_poly);
    let mut lods = Vec::new();
    if !options.lod_ratios.is_empty() && lod0_tris >= 24 {
        let mut targets: Vec<usize> = Vec::new();
        for &ratio in &options.lod_ratios {
            let t = ((lod0_tris as f64) * ratio).round() as usize;
            let clamped = t.max(12).min(lod0_tris.saturating_sub(1));
            if targets.last().is_none_or(|&prev| clamped < prev) && clamped >= 12 {
                targets.push(clamped);
            }
        }
        if !targets.is_empty() {
            if let Some(ref base_skin) = skin {
                for (i, &target) in targets.iter().enumerate() {
                    let (lod_mesh, lod_skin) =
                        simplify_skinned_mesh(&low_poly, base_skin, target, true)?;
                    let tc = count_mesh_triangles(&lod_mesh);
                    lods.push(LodEntry {
                        level: i + 1,
                        mesh: lod_mesh,
                        skin: Some(lod_skin),
                        triangle_count: tc,
                        max_distance_error: 0.0,
                        max_normal_error_deg: 0.0,
                    });
                }
                stages.push(format!("lods_skinned(count={})", lods.len()));
            } else if low_poly.vertices.len() <= 2048 && low_poly.faces.len() <= 4096 {
                let lod_opts = LodOptions {
                    method: LodMethod::Qem,
                    ..LodOptions::default()
                };
                let chain = lod_chain_with_options(&low_poly, &targets, 1.0e6, &lod_opts)?;
                let reports = assess_lods(&low_poly, &chain, &LodAssessmentOptions::default()).ok();
                for (i, q) in chain.into_iter().enumerate() {
                    let tc = count_mesh_triangles(&q.lod.mesh);
                    let (dist_err, norm_err) = reports
                        .as_ref()
                        .and_then(|rs| rs.get(i))
                        .and_then(|r| r.quality.reference.as_ref())
                        .map_or((q.max_cluster_error as f32, 0.0), |r| {
                            (
                                r.maximum_sampled_distance as f32,
                                r.maximum_sampled_normal_deviation_degrees as f32,
                            )
                        });
                    lods.push(LodEntry {
                        level: i + 1,
                        mesh: q.lod.mesh,
                        skin: None,
                        triangle_count: tc,
                        max_distance_error: dist_err,
                        max_normal_error_deg: norm_err,
                    });
                }
                stages.push(format!("lods_qem(count={})", lods.len()));
            } else {
                for (i, &target) in targets.iter().enumerate() {
                    let lod_mesh = simplify_any_size_qem(&low_poly, target, true)?;
                    let tc = count_mesh_triangles(&lod_mesh);
                    lods.push(LodEntry {
                        level: i + 1,
                        mesh: lod_mesh,
                        skin: None,
                        triangle_count: tc,
                        max_distance_error: 0.0,
                        max_normal_error_deg: 0.0,
                    });
                }
                stages.push(format!("lods_qem_large(count={})", lods.len()));
            }
        }
    }

    // Stage 7: Optional clipped-mesh volumetric VHACD convex collision hulls.
    let colliders = if options.build_vhacd_colliders {
        let parts = decompose_convex_vhacd(&low_poly, &VhacdOptions::default())?;
        stages.push(format!("vhacd_colliders(hulls={})", parts.len()));
        parts
    } else {
        Vec::new()
    };

    // Stage 8a: Package MOLDPAK1 (with optional KTX2 BC7 / BC1 compression).
    let pack_lods: Vec<(usize, PolyMesh, f32, f32)> = lods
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
    let pack_colliders: Vec<(String, String, PolyMesh)> = colliders
        .iter()
        .map(|c| (c.name.clone(), c.kind.clone(), c.mesh.clone()))
        .collect();
    let pack_asset = pack_asset_from_mesh(
        &options.asset_name,
        &low_poly,
        &pack_lods,
        &pack_colliders,
        &materials,
        &embedded_textures,
        skin.as_ref(),
    )?;

    let mut builder = MoldPackBuilder::new();
    builder.add_asset(pack_asset);
    let compressed_texture_count = match options.texture_compression {
        RemixTextureCompression::None => 0,
        RemixTextureCompression::Ktx2Bc1 => builder.compress_textures_ktx2()?,
        RemixTextureCompression::Ktx2Bc7 => builder.compress_textures_ktx2_bc7()?,
    };
    let raw_vram_bytes: u64 = builder
        .compressed_textures
        .iter()
        .map(|t| t.uncompressed_rgba8_vram_bytes())
        .sum();
    let compressed_vram_bytes: u64 = builder
        .compressed_textures
        .iter()
        .map(|t| t.compressed_vram_bytes())
        .sum();
    let vram_compression_ratio = if compressed_vram_bytes > 0 {
        raw_vram_bytes as f64 / compressed_vram_bytes as f64
    } else {
        1.0
    };
    let moldpack_bytes = builder.to_bytes()?;
    stages.push(format!(
        "moldpack(bytes={}, compressed_tex={compressed_texture_count})",
        moldpack_bytes.len()
    ));

    // Stage 8b: Export engine-ready GLB (skinned GLB when rigged, otherwise bundled LOD+collider GLB).
    let export_opts = ExportOptions {
        materials: materials.clone(),
        pivot: [0.0; 3],
    };
    // GLB embedded textures should only contain textures referenced by active material slots.
    let mut glb_textures = EmbeddedTextures::new();
    if let Some(m0) = materials.get(&0) {
        for tref in [
            m0.base_color_texture.as_ref(),
            m0.metallic_roughness_texture.as_ref(),
            m0.normal_texture.as_ref(),
            m0.occlusion_texture.as_ref(),
            m0.emissive_texture.as_ref(),
        ]
        .into_iter()
        .flatten()
        {
            if let Some(bytes) = embedded_textures.get(&tref.uri) {
                glb_textures.insert(tref.uri.clone(), bytes.clone());
            }
        }
    }

    let glb_bytes = if let Some(ref s) = skin {
        character_skin::glb_with_textures(
            &low_poly,
            s.binding.source_revision,
            s,
            &export_opts,
            &glb_textures,
        )?
    } else {
        let bundle_lods: Vec<BundleLod<'_>> = lods
            .iter()
            .map(|l| BundleLod {
                level: l.level,
                mesh: &l.mesh,
            })
            .collect();
        let bundle_colliders: Vec<BundleCollider<'_>> = colliders
            .iter()
            .map(|c| BundleCollider {
                name: &c.name,
                kind: &c.kind,
                mesh: &c.mesh,
            })
            .collect();
        let bundle = AssetBundle {
            asset_name: &options.asset_name,
            lod0: &low_poly,
            lods: &bundle_lods,
            colliders: &bundle_colliders,
        };
        glb_bundle(&bundle, &export_opts, &glb_textures)?
    };
    stages.push(format!("glb_export(bytes={})", glb_bytes.len()));

    let output_vertices = low_poly.vertices.len();
    let output_faces = low_poly.faces.len();
    let output_triangles = lod0_tris;
    let lod_triangle_counts: Vec<usize> = lods.iter().map(|l| l.triangle_count).collect();
    let report = RemixReport {
        asset_name: options.asset_name.clone(),
        input_vertices: prepared.input_vertices,
        input_triangles: prepared.input_triangles,
        output_vertices,
        output_faces,
        output_triangles,
        repaired_via_voxel: prepared.repaired_via_voxel,
        quad_retopo_applied: prepared.quad_retopo_applied,
        quad_ratio: prepared.quad_ratio,
        uv_mode: options.uv_mode,
        uv_coverage,
        baked_maps_count,
        bake_resolution,
        bake_hit_rate,
        bake_mean_ao,
        rig_bone_count: skin.as_ref().map_or(0, |s| s.bones.len()),
        lod_triangle_counts,
        collider_count: colliders.len(),
        texture_compression: options.texture_compression,
        compressed_texture_count,
        raw_vram_bytes,
        compressed_vram_bytes,
        vram_compression_ratio,
        moldpack_bytes_len: moldpack_bytes.len(),
        glb_bytes_len: glb_bytes.len(),
        stages,
    };

    Ok(RemixedAsset {
        mesh: low_poly,
        skin,
        lods,
        colliders,
        materials,
        embedded_textures,
        baked_maps,
        moldpack_bytes,
        glb_bytes,
        report,
    })
}

/// Runs the full one-command asset remix pipeline on CPU (`prepare_remix_low_poly` +
/// `finalize_remix_asset`). Bit-exact deterministic.
pub fn remix_mesh(
    high_poly: &PolyMesh,
    options: &RemixOptions,
) -> Result<RemixedAsset, ModelError> {
    let prepared = prepare_remix_low_poly(high_poly, options)?;
    finalize_remix_asset(high_poly, prepared, options, None)
}
