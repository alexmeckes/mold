//! Engine-ready GPU mesh buffers, PBR material builders, and direct asset exporters.

use crate::error::{MoldError, Result};
use mesh_model::{
    FaceId, PolyMesh, VertexId,
    game::{
        BakedMaps, SmartUvReport,
        export::{
            AlphaMode, AssetBundle, BundleCollider, BundleLod, EmbeddedTextures, Material,
            Options as ExportOptions, TextureReference,
        },
    },
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fmt::Write as _,
    path::Path,
};

/// Ergonomic PBR material builder that converts into [`mesh_model::game::export::Material`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PbrMaterial {
    name: String,
    base_color: [f32; 4],
    metallic: f32,
    roughness: f32,
    emissive: [f32; 3],
    double_sided: bool,
    alpha_mode: Option<AlphaMode>,
    alpha_cutoff: f32,
    normal_scale: Option<f32>,
    base_color_texture: Option<TextureReference>,
    metallic_roughness_texture: Option<TextureReference>,
    normal_texture: Option<TextureReference>,
    occlusion_texture: Option<TextureReference>,
    occlusion_strength: Option<f32>,
}

impl PbrMaterial {
    /// Construct a new PBR material with a name and linear RGBA `base_color` in `0.0..=1.0`.
    ///
    /// Defaults to non-metallic (`0.0`), mid-roughness (`0.5`), zero emissive, single-sided.
    pub fn new(name: impl Into<String>, base_color: [f32; 4]) -> Self {
        Self {
            name: name.into(),
            base_color,
            metallic: 0.0,
            roughness: 0.5,
            emissive: [0.0; 3],
            double_sided: false,
            alpha_mode: None,
            alpha_cutoff: 0.5,
            normal_scale: None,
            base_color_texture: None,
            metallic_roughness_texture: None,
            normal_texture: None,
            occlusion_texture: None,
            occlusion_strength: None,
        }
    }

    /// Set the metallic factor (`0.0..=1.0`).
    pub fn metallic(mut self, metallic: f32) -> Self {
        self.metallic = metallic;
        self
    }

    /// Set the roughness factor (`0.0..=1.0`).
    pub fn roughness(mut self, roughness: f32) -> Self {
        self.roughness = roughness;
        self
    }

    /// Set the linear RGB emissive factor (`0.0..=1.0` per channel).
    pub fn emissive(mut self, emissive: [f32; 3]) -> Self {
        self.emissive = emissive;
        self
    }

    /// Set whether back-face culling is disabled for this material.
    pub fn double_sided(mut self, double_sided: bool) -> Self {
        self.double_sided = double_sided;
        self
    }

    /// Set an explicit glTF alpha mode (`Opaque`, `Mask`, or `Blend`).
    pub fn alpha_mode(mut self, alpha_mode: AlphaMode) -> Self {
        self.alpha_mode = Some(alpha_mode);
        self
    }

    /// Set the alpha cutoff threshold (`0.0..=1.0`) used when `alpha_mode` is [`AlphaMode::Mask`].
    pub fn alpha_cutoff(mut self, alpha_cutoff: f32) -> Self {
        self.alpha_cutoff = alpha_cutoff;
        self
    }

    /// Set an optional normal-map strength scale (`>= 0.0`).
    pub fn normal_scale(mut self, normal_scale: f32) -> Self {
        self.normal_scale = Some(normal_scale);
        self
    }

    /// Attach a base-color (albedo) texture URI on UV channel 0.
    pub fn base_color_texture(mut self, uri: impl Into<String>) -> Self {
        self.base_color_texture = Some(TextureReference {
            uri: uri.into(),
            tex_coord: 0,
        });
        self
    }

    /// Attach a metallic-roughness texture URI on UV channel 0.
    pub fn metallic_roughness_texture(mut self, uri: impl Into<String>) -> Self {
        self.metallic_roughness_texture = Some(TextureReference {
            uri: uri.into(),
            tex_coord: 0,
        });
        self
    }

    /// Attach a tangent-space normal map texture URI on UV channel 0.
    pub fn normal_texture(mut self, uri: impl Into<String>) -> Self {
        self.normal_texture = Some(TextureReference {
            uri: uri.into(),
            tex_coord: 0,
        });
        self
    }

    /// Attach an ambient-occlusion texture URI on UV channel 0.
    pub fn occlusion_texture(mut self, uri: impl Into<String>) -> Self {
        self.occlusion_texture = Some(TextureReference {
            uri: uri.into(),
            tex_coord: 0,
        });
        self
    }

    /// Set the ambient-occlusion strength factor (`0.0..=1.0`).
    pub fn occlusion_strength(mut self, strength: f32) -> Self {
        self.occlusion_strength = Some(strength);
        self
    }

    /// Validate material fields against Mold's finite glTF 2.0 PBR contract.
    pub(crate) fn validate(&self) -> Result<()> {
        let trimmed = self.name.trim();
        if trimmed.is_empty() || trimmed.len() > 256 || trimmed.chars().any(char::is_control) {
            return Err(MoldError::InvalidArgument(
                "material name must be non-empty, <= 256 bytes, and contain no control characters"
                    .into(),
            ));
        }
        if self
            .base_color
            .iter()
            .chain([&self.metallic, &self.roughness, &self.alpha_cutoff])
            .any(|v| !v.is_finite() || !(0.0..=1.0).contains(v))
        {
            return Err(MoldError::InvalidArgument(
                "material base_color, metallic, roughness, and alpha_cutoff must be finite in 0.0..=1.0"
                    .into(),
            ));
        }
        if self
            .emissive
            .iter()
            .any(|v| !v.is_finite() || !(0.0..=1.0).contains(v))
        {
            return Err(MoldError::InvalidArgument(
                "material emissive channels must be finite in 0.0..=1.0".into(),
            ));
        }
        if self.normal_scale.is_some_and(|s| !s.is_finite() || s < 0.0) {
            return Err(MoldError::InvalidArgument(
                "material normal_scale must be finite and non-negative".into(),
            ));
        }
        if self
            .occlusion_strength
            .is_some_and(|s| !s.is_finite() || !(0.0..=1.0).contains(&s))
        {
            return Err(MoldError::InvalidArgument(
                "material occlusion_strength must be finite in 0.0..=1.0".into(),
            ));
        }
        for texture in [
            &self.base_color_texture,
            &self.metallic_roughness_texture,
            &self.normal_texture,
            &self.occlusion_texture,
        ]
        .into_iter()
        .flatten()
        {
            if texture.uri.is_empty()
                || texture.uri.len() > 4096
                || texture.uri.chars().any(char::is_control)
                || texture.tex_coord > 1
            {
                return Err(MoldError::InvalidArgument(
                    "material texture URI must be non-empty, <= 4096 bytes, contain no control characters, and use UV channel 0 or 1"
                        .into(),
                ));
            }
        }
        Ok(())
    }

    /// Convert into [`mesh_model::game::export::Material`] for GLB export or GPU material tables.
    pub fn into_export_material(self) -> Material {
        Material {
            base_color: self.base_color,
            metallic: self.metallic,
            roughness: self.roughness,
            double_sided: self.double_sided,
            alpha_mode: self.alpha_mode,
            alpha_cutoff: self.alpha_cutoff,
            base_color_texture: self.base_color_texture,
            metallic_roughness_texture: self.metallic_roughness_texture,
            normal_texture: self.normal_texture,
            occlusion_texture: self.occlusion_texture,
            occlusion_strength: self.occlusion_strength,
            name: Some(self.name),
            emissive_factor: self.emissive,
            normal_scale: self.normal_scale,
            emissive_texture: None,
        }
    }
}

impl From<PbrMaterial> for Material {
    fn from(value: PbrMaterial) -> Self {
        value.into_export_material()
    }
}

/// Contiguous draw-call slice within an [`EngineMesh`] bound to one deduplicated material.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubMesh {
    /// Index into [`EngineAsset::materials`].
    pub material_index: usize,
    /// Authored Mold material slot ID on the source polygon faces.
    pub material_slot: u32,
    /// Starting index in [`EngineMesh::indices`].
    pub index_offset: u32,
    /// Number of indices (`3 * triangles`) in this draw slice.
    pub index_count: u32,
}

/// Direct GPU-ready indexed triangle mesh ready to upload into `wgpu` vertex and index buffers.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EngineMesh {
    pub name: String,
    pub lod_level: usize,
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
    /// Unit tangent vectors with bitangent handedness in `w` (`+1.0` or `-1.0`).
    pub tangents: Vec<[f32; 4]>,
    /// Optional per-vertex linear RGBA vertex colors (`COLOR_0`), aligned 1:1 with `positions`
    /// when present and empty when no vertex colors were authored.
    pub colors: Vec<[f32; 4]>,
    pub indices: Vec<u32>,
    pub submeshes: Vec<SubMesh>,
    pub triangle_count: usize,
    pub bounds: ([f32; 3], [f32; 3]),
    pub max_distance_error: f32,
    pub max_normal_error_deg: f32,
}

/// Direct physics-ready convex collision proxy mesh.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ColliderMesh {
    pub name: String,
    pub kind: String,
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub indices: Vec<u32>,
    pub bounds: ([f32; 3], [f32; 3]),
}

/// Complete engine-ready asset containing direct GPU buffers (`LOD0..LODn`, materials, colliders)
/// plus zero-argument GLB and OBJ export helpers.
#[derive(Clone, Debug)]
pub struct EngineAsset {
    pub name: String,
    /// Deduplicated PBR materials ordered to match [`SubMesh::material_index`].
    pub materials: Vec<Material>,
    pub lod0: EngineMesh,
    /// Simplified visual meshes (`LOD1..LODn`).
    pub lods: Vec<EngineMesh>,
    pub colliders: Vec<ColliderMesh>,
    pub uv_report: Option<SmartUvReport>,
    pub collider_containment: Option<f32>,
    pub baked_maps: Option<BakedMaps>,
    pub embedded_textures: EmbeddedTextures,
    pub(crate) source_lod0: PolyMesh,
    pub(crate) source_lods: Vec<(usize, PolyMesh)>,
    pub(crate) source_colliders: Vec<(String, String, PolyMesh)>,
    pub(crate) export_options: ExportOptions,
}

impl EngineAsset {
    /// Encode this complete asset (`LOD0`, all `LOD1..LODn`, deduplicated PBR materials, embedded
    /// baked textures, and collision proxies) as a glTF 2.0 binary (`.glb`) buffer.
    pub fn to_glb_bytes(&self) -> Result<Vec<u8>> {
        export_glb_bundle(
            &self.name,
            &self.source_lod0,
            &self.source_lods,
            &self.source_colliders,
            &self.export_options,
            &self.embedded_textures,
        )
    }

    /// Write this complete asset as a `.glb` file and return the byte count written.
    pub fn write_glb(&self, path: impl AsRef<Path>) -> Result<usize> {
        let bytes = self.to_glb_bytes()?;
        std::fs::write(path.as_ref(), &bytes)?;
        Ok(bytes.len())
    }

    /// Export `LOD0` as a Wavefront `.obj` string preserving vertices, UVs, normals, and materials.
    pub fn to_obj_string(&self) -> Result<String> {
        mesh_to_obj_string(&self.source_lod0, &self.export_options.materials)
    }
}

pub(crate) fn validate_asset_name(name: &str) -> Result<()> {
    if name.is_empty() || name.chars().count() > 128 || name.chars().any(char::is_control) {
        return Err(MoldError::InvalidArgument(
            "asset name must be non-empty, <= 128 characters, and contain no control characters"
                .into(),
        ));
    }
    Ok(())
}

fn filter_embedded_textures(
    lod0: &PolyMesh,
    lods: &[(usize, PolyMesh)],
    options: &ExportOptions,
    embedded_textures: &EmbeddedTextures,
) -> EmbeddedTextures {
    if embedded_textures.is_empty() {
        return EmbeddedTextures::new();
    }
    let mut used_slots = BTreeSet::<u32>::new();
    for face in lod0.faces.values() {
        used_slots.insert(face.material);
    }
    for (_, lod_mesh) in lods {
        for face in lod_mesh.faces.values() {
            used_slots.insert(face.material);
        }
    }
    let referenced_uris: BTreeSet<&str> = options
        .materials
        .iter()
        .filter(|(id, _)| used_slots.contains(id))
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
    embedded_textures
        .iter()
        .filter(|(uri, _)| referenced_uris.contains(uri.as_str()))
        .map(|(uri, bytes)| (uri.clone(), bytes.clone()))
        .collect()
}

pub(crate) fn export_glb_bundle(
    name: &str,
    lod0: &PolyMesh,
    lods: &[(usize, PolyMesh)],
    colliders: &[(String, String, PolyMesh)],
    options: &ExportOptions,
    embedded_textures: &EmbeddedTextures,
) -> Result<Vec<u8>> {
    validate_asset_name(name)?;
    let bundle_lods: Vec<BundleLod<'_>> = lods
        .iter()
        .map(|(level, mesh)| BundleLod {
            level: *level,
            mesh,
        })
        .collect();
    let bundle_colliders: Vec<BundleCollider<'_>> = colliders
        .iter()
        .map(|(col_name, kind, mesh)| BundleCollider {
            name: col_name.as_str(),
            kind: kind.as_str(),
            mesh,
        })
        .collect();
    let bundle = AssetBundle {
        asset_name: name,
        lod0,
        lods: &bundle_lods,
        colliders: &bundle_colliders,
    };
    let filtered_textures = filter_embedded_textures(lod0, lods, options, embedded_textures);
    Ok(mesh_model::game::export::glb_bundle(
        &bundle,
        options,
        &filtered_textures,
    )?)
}

pub(crate) fn build_engine_mesh(
    name: String,
    lod_level: usize,
    mesh: &PolyMesh,
    slot_to_index: &BTreeMap<u32, usize>,
    max_distance_error: f32,
    max_normal_error_deg: f32,
) -> Result<EngineMesh> {
    if mesh.faces.is_empty() || mesh.vertices.is_empty() {
        return Err(MoldError::InvalidArgument(
            "cannot build EngineMesh from an empty mesh".into(),
        ));
    }
    mesh_model::validate(mesh)?;
    let (normals, face_tris) = mesh_model::shading::corner_normals_with_face_triangles(mesh)?;
    let tri_tangents = mesh_model::game::export::tangents(mesh)?;
    let triangle_count = face_tris.len();

    let mut groups: BTreeMap<u32, Vec<(usize, FaceId, [usize; 3])>> = BTreeMap::new();
    for (tri_idx, (face_id, corners)) in face_tris.into_iter().enumerate() {
        let slot = mesh.faces[&face_id].material;
        groups
            .entry(slot)
            .or_default()
            .push((tri_idx, face_id, corners));
    }

    let has_colors = !mesh.game_attributes.colors.is_empty();
    let mut positions = Vec::with_capacity(triangle_count * 2);
    let mut out_normals = Vec::with_capacity(triangle_count * 2);
    let mut uvs = Vec::with_capacity(triangle_count * 2);
    let mut tangents = Vec::with_capacity(triangle_count * 2);
    let mut colors = if has_colors {
        Vec::with_capacity(triangle_count * 2)
    } else {
        Vec::new()
    };
    let mut indices = Vec::with_capacity(triangle_count * 3);
    let mut submeshes = Vec::with_capacity(groups.len());

    let mut min_b = [f32::INFINITY; 3];
    let mut max_b = [f32::NEG_INFINITY; 3];

    type VertexKey = ([u32; 3], [u32; 3], [u32; 2], [u32; 4], [u32; 4]);

    for (material_slot, tris) in groups {
        let material_index = *slot_to_index.get(&material_slot).ok_or_else(|| {
            MoldError::InvalidArgument(format!(
                "missing deduplicated material slot {material_slot}"
            ))
        })?;
        let index_offset = u32::try_from(indices.len())
            .map_err(|_| MoldError::InvalidArgument("mesh index count exceeds u32".into()))?;
        let mut vertex_map: HashMap<VertexKey, u32> = HashMap::with_capacity(tris.len() * 2);

        for (tri_idx, face_id, corners) in tris {
            let face = &mesh.faces[&face_id];
            let face_colors = if has_colors {
                mesh.game_attributes.colors.get(&face_id)
            } else {
                None
            };
            for (k, corner) in corners.into_iter().enumerate() {
                let pos = mesh.vertices[&face.vertices[corner]];
                let norm = normals[tri_idx][k];
                let uv = face.corner_uvs[corner];
                let tan = tri_tangents[tri_idx][k];
                let color = if has_colors {
                    face_colors
                        .and_then(|v| v.get(corner).copied())
                        .unwrap_or([1.0, 1.0, 1.0, 1.0])
                } else {
                    [0.0; 4]
                };

                min_b = std::array::from_fn(|k| min_b[k].min(pos[k]));
                max_b = std::array::from_fn(|k| max_b[k].max(pos[k]));

                let key: VertexKey = (
                    pos.map(f32::to_bits),
                    norm.map(f32::to_bits),
                    uv.map(f32::to_bits),
                    tan.map(f32::to_bits),
                    if has_colors {
                        color.map(f32::to_bits)
                    } else {
                        [0u32; 4]
                    },
                );
                let vert_idx = if let Some(&existing) = vertex_map.get(&key) {
                    existing
                } else {
                    let next = u32::try_from(positions.len()).map_err(|_| {
                        MoldError::InvalidArgument("mesh vertex count exceeds u32".into())
                    })?;
                    positions.push(pos);
                    out_normals.push(norm);
                    uvs.push(uv);
                    tangents.push(tan);
                    if has_colors {
                        colors.push(color);
                    }
                    vertex_map.insert(key, next);
                    next
                };
                indices.push(vert_idx);
            }
        }

        let end_index = u32::try_from(indices.len())
            .map_err(|_| MoldError::InvalidArgument("mesh index count exceeds u32".into()))?;
        submeshes.push(SubMesh {
            material_index,
            material_slot,
            index_offset,
            index_count: end_index - index_offset,
        });
    }

    Ok(EngineMesh {
        name,
        lod_level,
        positions,
        normals: out_normals,
        uvs,
        tangents,
        colors,
        indices,
        submeshes,
        triangle_count,
        bounds: (min_b, max_b),
        max_distance_error,
        max_normal_error_deg,
    })
}

pub(crate) fn build_collider_mesh(
    name: String,
    kind: String,
    mesh: &PolyMesh,
) -> Result<ColliderMesh> {
    if mesh.faces.is_empty() || mesh.vertices.is_empty() {
        return Err(MoldError::InvalidArgument(
            "cannot build ColliderMesh from an empty mesh".into(),
        ));
    }
    mesh_model::validate(mesh)?;
    let (normals, face_tris) = mesh_model::shading::corner_normals_with_face_triangles(mesh)?;
    let tri_count = face_tris.len();

    let mut positions = Vec::with_capacity(tri_count * 2);
    let mut out_normals = Vec::with_capacity(tri_count * 2);
    let mut indices = Vec::with_capacity(tri_count * 3);
    let mut min_b = [f32::INFINITY; 3];
    let mut max_b = [f32::NEG_INFINITY; 3];

    type ColKey = ([u32; 3], [u32; 3]);
    let mut vertex_map: HashMap<ColKey, u32> = HashMap::with_capacity(tri_count * 2);

    for (tri_idx, (face_id, corners)) in face_tris.into_iter().enumerate() {
        let face = &mesh.faces[&face_id];
        for (k, corner) in corners.into_iter().enumerate() {
            let pos = mesh.vertices[&face.vertices[corner]];
            let norm = normals[tri_idx][k];
            min_b = std::array::from_fn(|k| min_b[k].min(pos[k]));
            max_b = std::array::from_fn(|k| max_b[k].max(pos[k]));
            let key: ColKey = (pos.map(f32::to_bits), norm.map(f32::to_bits));
            let vert_idx = if let Some(&existing) = vertex_map.get(&key) {
                existing
            } else {
                let next = u32::try_from(positions.len()).map_err(|_| {
                    MoldError::InvalidArgument("collider vertex count exceeds u32".into())
                })?;
                positions.push(pos);
                out_normals.push(norm);
                vertex_map.insert(key, next);
                next
            };
            indices.push(vert_idx);
        }
    }

    Ok(ColliderMesh {
        name,
        kind,
        positions,
        normals: out_normals,
        indices,
        bounds: (min_b, max_b),
    })
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn build_engine_asset(
    name: &str,
    lod0_mesh: &PolyMesh,
    lods: &[(usize, PolyMesh, f32, f32)],
    colliders: &[(String, String, PolyMesh)],
    registered_materials: &BTreeMap<u32, Material>,
    uv_report: Option<SmartUvReport>,
    collider_containment: Option<f32>,
    baked_maps: Option<BakedMaps>,
    embedded_textures: EmbeddedTextures,
) -> Result<EngineAsset> {
    validate_asset_name(name)?;
    if lod0_mesh.faces.is_empty() || lod0_mesh.vertices.is_empty() {
        return Err(MoldError::InvalidArgument(
            "cannot build EngineAsset from an empty mesh".into(),
        ));
    }

    let mut used_slots = BTreeSet::<u32>::new();
    for face in lod0_mesh.faces.values() {
        used_slots.insert(face.material);
    }
    for (_, lod_mesh, _, _) in lods {
        for face in lod_mesh.faces.values() {
            used_slots.insert(face.material);
        }
    }

    let mut materials = Vec::with_capacity(used_slots.len());
    let mut slot_to_index = BTreeMap::<u32, usize>::new();
    for slot in used_slots {
        let mat = registered_materials
            .get(&slot)
            .cloned()
            .unwrap_or_else(|| Material {
                name: Some(format!("material_{slot}")),
                ..Default::default()
            });
        let index = materials.len();
        materials.push(mat);
        slot_to_index.insert(slot, index);
    }

    let lod0 = build_engine_mesh(
        format!("{name}_LOD0"),
        0,
        lod0_mesh,
        &slot_to_index,
        0.0,
        0.0,
    )?;

    let mut engine_lods = Vec::with_capacity(lods.len());
    let mut source_lods = Vec::with_capacity(lods.len());
    for (level, lod_mesh, max_dist, max_norm) in lods {
        engine_lods.push(build_engine_mesh(
            format!("{name}_LOD{level}"),
            *level,
            lod_mesh,
            &slot_to_index,
            *max_dist,
            *max_norm,
        )?);
        source_lods.push((*level, lod_mesh.clone()));
    }

    let mut engine_colliders = Vec::with_capacity(colliders.len());
    let mut source_colliders = Vec::with_capacity(colliders.len());
    for (col_name, kind, col_mesh) in colliders {
        engine_colliders.push(build_collider_mesh(
            col_name.clone(),
            kind.clone(),
            col_mesh,
        )?);
        source_colliders.push((col_name.clone(), kind.clone(), col_mesh.clone()));
    }

    let export_options = ExportOptions {
        materials: registered_materials.clone(),
        pivot: [0.0; 3],
    };

    Ok(EngineAsset {
        name: name.to_owned(),
        materials,
        lod0,
        lods: engine_lods,
        colliders: engine_colliders,
        uv_report,
        collider_containment,
        baked_maps,
        embedded_textures,
        source_lod0: lod0_mesh.clone(),
        source_lods,
        source_colliders,
        export_options,
    })
}

fn obj_material_token(slot: u32, materials: &BTreeMap<u32, Material>) -> String {
    if let Some(name) = materials.get(&slot).and_then(|m| m.name.as_deref())
        && !name.is_empty()
        && !name.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return name.to_owned();
    }
    format!("material_{slot}")
}

/// Export a validated `PolyMesh` into a Wavefront `.obj` string.
pub(crate) fn mesh_to_obj_string(
    mesh: &PolyMesh,
    materials: &BTreeMap<u32, Material>,
) -> Result<String> {
    if mesh.faces.is_empty() || mesh.vertices.is_empty() {
        return Err(MoldError::InvalidArgument(
            "cannot export an empty mesh to OBJ".into(),
        ));
    }
    mesh_model::validate(mesh)?;
    let (triangulation, normals) = mesh_model::shading::triangulate_with_corner_normals(mesh)?;

    let mut slots = HashMap::with_capacity(triangulation.vertex_ids.len());
    for (i, &id) in triangulation.vertex_ids.iter().enumerate() {
        slots.insert(id, i + 1);
    }

    let total_corners: usize = mesh.faces.values().map(|f| f.vertices.len()).sum();
    let estimated_bytes = 256 + mesh.vertices.len() * 32 + total_corners * 24 + normals.len() * 128;
    let mut text = String::with_capacity(estimated_bytes);
    text.push_str("# Mold owned mesh kernel; polygon OBJ; corner UVs and material groups\n");

    for p in mesh.vertices.values() {
        let _ = writeln!(text, "v {} {} {}", p[0], p[1], p[2]);
    }
    for f in mesh.faces.values() {
        for uv in &f.corner_uvs {
            let _ = writeln!(text, "vt {} {}", uv[0], uv[1]);
        }
    }
    for tri in &normals {
        for n in tri {
            let _ = writeln!(text, "vn {} {} {}", n[0], n[1], n[2]);
        }
    }

    let mut corner = 1usize;
    let mut triangle_offset = 0usize;
    let mut normal_slots: Vec<usize> = Vec::new();
    let mut corner_lookup: HashMap<VertexId, usize> = HashMap::new();

    for (id, f) in &mesh.faces {
        let mat_token = obj_material_token(f.material, materials);
        let _ = writeln!(text, "usemtl {mat_token}");

        let mut triangle_end = triangle_offset;
        while triangle_end < triangulation.triangle_faces.len()
            && triangulation.triangle_faces[triangle_end] == *id
        {
            triangle_end += 1;
        }
        let face_tris = &triangulation.mesh.triangles[triangle_offset..triangle_end];
        let use_map = f.vertices.len() > 8;
        if use_map {
            corner_lookup.clear();
            for (k, &vid) in f.vertices.iter().enumerate() {
                corner_lookup.insert(vid, k);
            }
        }
        let corner_index = |v_slot: u32, map: &HashMap<VertexId, usize>| -> usize {
            let vid = triangulation.vertex_ids[v_slot as usize];
            if use_map {
                map[&vid]
            } else {
                f.vertices
                    .iter()
                    .position(|&v| v == vid)
                    .expect("triangulated vertex belongs to face")
            }
        };

        if f.hole_starts.is_empty() && f.quad_diagonal.is_none() {
            normal_slots.clear();
            normal_slots.resize(f.vertices.len(), 0);
            for (i, triangle) in face_tris.iter().enumerate() {
                for (j, &v_slot) in triangle.iter().enumerate() {
                    let k = corner_index(v_slot, &corner_lookup);
                    if normal_slots[k] == 0 {
                        normal_slots[k] = (triangle_offset + i) * 3 + j + 1;
                    }
                }
            }
            text.push('f');
            for (k, v) in f.vertices.iter().enumerate() {
                let _ = write!(text, " {}/{}/{}", slots[v], corner + k, normal_slots[k]);
            }
            text.push('\n');
        } else {
            for (i, triangle) in face_tris.iter().enumerate() {
                text.push('f');
                for (j, &v_slot) in triangle.iter().enumerate() {
                    let k = corner_index(v_slot, &corner_lookup);
                    let _ = write!(
                        text,
                        " {}/{}/{}",
                        v_slot as usize + 1,
                        corner + k,
                        (triangle_offset + i) * 3 + j + 1
                    );
                }
                text.push('\n');
            }
        }

        corner += f.vertices.len();
        triangle_offset = triangle_end;
    }

    Ok(text)
}
