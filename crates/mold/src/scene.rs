//! Ergonomic instanced world-scene builder, terrain placement/scatter, and zero-parse GPU export.

use crate::{
    EngineAsset, Model,
    error::{MoldError, Result},
};
use mesh_model::scene::{
    ExclusionZone, ScatterOptions, SceneAsset, SceneGraph, SceneInstance, export_scene_glb,
    quat_from_euler_deg, quat_to_matrix_col_major, sample_surface_height, scatter_on_surface,
    scene_bounds,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

/// Direct GPU-ready instance transform referencing a prototype in [`EngineScene::prototypes`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EngineInstance {
    pub name: String,
    pub prototype: String,
    pub layer: String,
    pub translation: [f32; 3],
    pub rotation_quat: [f32; 4],
    pub scale: [f32; 3],
    /// Precomputed column-major 4x4 TRS world transform matrix ready for `wgpu` instance buffers.
    pub matrix: [f32; 16],
}

/// Zero-parse instanced world scene for **Kiln** and **Primitive** containing deduplicated
/// GPU-ready [`EngineAsset`] prototypes (preserving LODs, colliders, PBR materials, and embedded
/// textures), instanced transforms, and combined world-space bounds.
#[derive(Clone, Debug)]
pub struct EngineScene {
    pub name: String,
    pub prototypes: BTreeMap<String, EngineAsset>,
    pub instances: Vec<EngineInstance>,
    pub bounds: ([f32; 3], [f32; 3]),
}

/// Fluent instanced world-scene builder supporting shared prototype meshes, terrain height
/// sampling, Poisson-disk surface scatter with exclusion zones, instanced `.glb` export, and
/// direct [`EngineScene`] materialization.
#[derive(Clone, Debug)]
pub struct Scene {
    name: String,
    assets: BTreeMap<String, SceneAsset>,
    prototypes: BTreeMap<String, EngineAsset>,
    terrain_asset: Option<String>,
    instances: Vec<SceneInstance>,
    exclusion_zones: Vec<ExclusionZone>,
}

impl Scene {
    /// Create an empty instanced scene named `name`.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            assets: BTreeMap::new(),
            prototypes: BTreeMap::new(),
            terrain_asset: None,
            instances: Vec::new(),
            exclusion_zones: Vec::new(),
        }
    }

    /// Return the scene name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Register a reusable prototype asset from `model`, preserving its PBR materials, LODs,
    /// colliders, and embedded textures for [`Scene::to_engine_scene`].
    pub fn add_asset(mut self, name: impl Into<String>, model: &Model) -> Result<Self> {
        let name = name.into();
        validate_scene_name(&name, "asset")?;
        if self.assets.contains_key(&name) {
            return Err(MoldError::InvalidArgument(format!(
                "duplicate scene asset name '{name}'"
            )));
        }
        let mesh = model.mesh();
        if mesh.faces.is_empty() || mesh.vertices.is_empty() {
            return Err(MoldError::InvalidArgument(format!(
                "scene asset '{name}' requires a non-empty mesh"
            )));
        }
        let engine_asset = model.to_engine_asset(&name)?;
        self.assets.insert(
            name.clone(),
            SceneAsset {
                mesh: mesh.clone(),
                materials: model.export_materials().clone(),
            },
        );
        self.prototypes.insert(name, engine_asset);
        Ok(self)
    }

    /// Register the terrain surface asset, set it as the active terrain for placement/scatter,
    /// and place a `"terrain"` instance at the world origin `[0.0, 0.0, 0.0]`.
    pub fn set_terrain(mut self, name: impl Into<String>, model: &Model) -> Result<Self> {
        let name = name.into();
        if self.terrain_asset.is_some() {
            return Err(MoldError::InvalidArgument(
                "scene terrain is already set".into(),
            ));
        }
        self = self.add_asset(name.clone(), model)?;
        self.terrain_asset = Some(name.clone());
        self.place(
            "terrain",
            name,
            "terrain",
            [0.0, 0.0, 0.0],
            [0.0, 0.0, 0.0],
            [1.0, 1.0, 1.0],
        )
    }

    /// Add a circular 2D XY exclusion zone applied to subsequent [`Scene::scatter_on_terrain`]
    /// calls.
    pub fn add_exclusion_circle(mut self, center: [f32; 2], radius: f32) -> Self {
        self.exclusion_zones
            .push(ExclusionZone::Circle { center, radius });
        self
    }

    /// Add an axis-aligned 2D XY exclusion box applied to subsequent [`Scene::scatter_on_terrain`]
    /// calls.
    pub fn add_exclusion_box(mut self, min: [f32; 2], max: [f32; 2]) -> Self {
        self.exclusion_zones.push(ExclusionZone::Box { min, max });
        self
    }

    /// Place a named instance of `asset_name` on `layer` with world `translation`, XYZ Euler
    /// `rotation_deg` in degrees, and positive non-uniform `scale`.
    pub fn place(
        mut self,
        instance_name: impl Into<String>,
        asset_name: impl Into<String>,
        layer: impl Into<String>,
        translation: [f32; 3],
        rotation_deg: [f64; 3],
        scale: [f32; 3],
    ) -> Result<Self> {
        let instance_name = instance_name.into();
        let asset_name = asset_name.into();
        let layer = layer.into();
        validate_scene_name(&instance_name, "instance")?;
        validate_scene_name(&layer, "layer")?;
        if self.instances.iter().any(|inst| inst.name == instance_name) {
            return Err(MoldError::InvalidArgument(format!(
                "duplicate scene instance name '{instance_name}'"
            )));
        }
        if !self.assets.contains_key(&asset_name) {
            return Err(MoldError::InvalidArgument(format!(
                "unknown scene asset '{asset_name}'"
            )));
        }
        if translation.iter().any(|v| !v.is_finite()) {
            return Err(MoldError::InvalidArgument(
                "scene placement translation must be finite".into(),
            ));
        }
        if rotation_deg.iter().any(|v| !v.is_finite()) {
            return Err(MoldError::InvalidArgument(
                "scene placement rotation_deg must be finite".into(),
            ));
        }
        if scale.iter().any(|v| !v.is_finite() || *v <= 0.0) {
            return Err(MoldError::InvalidArgument(
                "scene placement scale must be finite and positive".into(),
            ));
        }

        let rotation_quat = quat_from_euler_deg(rotation_deg);
        self.instances.push(SceneInstance {
            name: instance_name,
            asset: asset_name,
            layer,
            translation,
            rotation_quat,
            scale,
        });
        Ok(self)
    }

    /// Raycast vertically onto the registered terrain asset at `xy`, sink by `sink_offset` along
    /// `-Z`, and place a named instance of `asset_name`.
    #[allow(clippy::too_many_arguments)]
    pub fn place_on_terrain(
        self,
        instance_name: impl Into<String>,
        asset_name: impl Into<String>,
        layer: impl Into<String>,
        xy: [f32; 2],
        rotation_deg: [f64; 3],
        scale: [f32; 3],
        sink_offset: f32,
    ) -> Result<Self> {
        if xy.iter().any(|v| !v.is_finite()) {
            return Err(MoldError::InvalidArgument(
                "terrain placement xy must be finite".into(),
            ));
        }
        if !sink_offset.is_finite() {
            return Err(MoldError::InvalidArgument(
                "terrain placement sink_offset must be finite".into(),
            ));
        }
        let terrain_name = self.terrain_asset.as_deref().ok_or_else(|| {
            MoldError::InvalidArgument(
                "place_on_terrain requires a terrain asset; call set_terrain first".into(),
            )
        })?;
        let terrain = self.assets.get(terrain_name).ok_or_else(|| {
            MoldError::InvalidArgument(format!(
                "registered terrain asset '{terrain_name}' is missing"
            ))
        })?;
        let Some((z, _normal)) = sample_surface_height(&terrain.mesh, xy)? else {
            return Err(MoldError::InvalidArgument(format!(
                "terrain surface '{terrain_name}' has no hit at xy = [{}, {}]",
                xy[0], xy[1]
            )));
        };
        let placed_z = z - sink_offset;
        if !placed_z.is_finite() {
            return Err(MoldError::InvalidArgument(
                "computed terrain placement height exceeds finite f32 range".into(),
            ));
        }
        self.place(
            instance_name,
            asset_name,
            layer,
            [xy[0], xy[1], placed_z],
            rotation_deg,
            scale,
        )
    }

    /// Deterministically scatter instances of `asset_name` onto the registered terrain asset on
    /// `layer_name`, applying all scene-level exclusion zones in addition to
    /// `options.exclusion_zones`.
    pub fn scatter_on_terrain(
        mut self,
        layer_name: impl Into<String>,
        asset_name: impl Into<String>,
        mut options: ScatterOptions,
    ) -> Result<Self> {
        let layer_name = layer_name.into();
        let asset_name = asset_name.into();
        validate_scene_name(&layer_name, "layer")?;
        if !self.assets.contains_key(&asset_name) {
            return Err(MoldError::InvalidArgument(format!(
                "unknown scene asset '{asset_name}'"
            )));
        }
        let terrain_name = self.terrain_asset.as_deref().ok_or_else(|| {
            MoldError::InvalidArgument(
                "scatter_on_terrain requires a terrain asset; call set_terrain first".into(),
            )
        })?;
        let terrain = self.assets.get(terrain_name).ok_or_else(|| {
            MoldError::InvalidArgument(format!(
                "registered terrain asset '{terrain_name}' is missing"
            ))
        })?;

        options
            .exclusion_zones
            .extend(self.exclusion_zones.iter().cloned());
        let scattered = scatter_on_surface(&terrain.mesh, &asset_name, &layer_name, &options)?;

        let mut used_names: BTreeSet<String> = self
            .instances
            .iter()
            .map(|inst| inst.name.clone())
            .collect();
        for mut inst in scattered {
            if inst.name.is_empty() {
                inst.name = format!("{layer_name}_{asset_name}");
            }
            if !used_names.insert(inst.name.clone()) {
                let base = inst.name.clone();
                let mut suffix = 1usize;
                loop {
                    let candidate = format!("{base}_{suffix}");
                    if used_names.insert(candidate.clone()) {
                        inst.name = candidate;
                        break;
                    }
                    suffix += 1;
                }
            }
            self.instances.push(inst);
        }

        Ok(self)
    }

    /// Return the number of placed instances currently in the scene.
    pub fn instance_count(&self) -> usize {
        self.instances.len()
    }

    /// Return the number of registered prototype assets currently in the scene.
    pub fn prototype_count(&self) -> usize {
        self.assets.len()
    }

    /// Borrow all currently placed scene instances.
    pub fn instances(&self) -> &[SceneInstance] {
        &self.instances
    }

    /// Snapshot the scene into a kernel [`SceneGraph`] suitable for bounds or GLB export.
    pub fn to_graph(&self) -> SceneGraph {
        SceneGraph {
            name: self.name.clone(),
            assets: self.assets.clone(),
            instances: self.instances.clone(),
        }
    }

    /// Export this instanced scene as a deduplicated glTF 2.0 binary (`.glb`) buffer.
    pub fn to_glb_bytes(&self) -> Result<Vec<u8>> {
        Ok(export_scene_glb(&self.to_graph())?)
    }

    /// Export and write this instanced scene as a `.glb` file at `path`.
    pub fn write_glb(&self, path: impl AsRef<Path>) -> Result<()> {
        let bytes = self.to_glb_bytes()?;
        std::fs::write(path.as_ref(), bytes)?;
        Ok(())
    }

    /// Materialize a zero-parse [`EngineScene`] with GPU-ready prototype [`EngineAsset`]s,
    /// column-major instance matrices, and combined world-space bounds.
    pub fn to_engine_scene(&self) -> Result<EngineScene> {
        let graph = self.to_graph();
        let bounds = scene_bounds(&graph)?;
        let instances = self
            .instances
            .iter()
            .map(|inst| EngineInstance {
                name: inst.name.clone(),
                prototype: inst.asset.clone(),
                layer: inst.layer.clone(),
                translation: inst.translation,
                rotation_quat: inst.rotation_quat,
                scale: inst.scale,
                matrix: quat_to_matrix_col_major(inst.translation, inst.rotation_quat, inst.scale),
            })
            .collect();
        Ok(EngineScene {
            name: self.name.clone(),
            prototypes: self.prototypes.clone(),
            instances,
            bounds,
        })
    }
}

fn validate_scene_name(name: &str, kind: &str) -> Result<()> {
    if name.is_empty() || name.len() > 128 || name.chars().any(char::is_control) {
        return Err(MoldError::InvalidArgument(format!(
            "scene {kind} name must be 1..=128 non-control characters"
        )));
    }
    Ok(())
}
