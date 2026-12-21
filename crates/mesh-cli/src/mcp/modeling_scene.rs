//! Phase 17 flat instanced scene-composition MCP verb (`build_scene`).
use super::*;
use mesh_model::{
    game::{GameOperation, HeightfieldDiagonal, Surface, export::Material},
    moldpack::{
        MOLDPAK_FLAG_INDEXED, MoldPack, PackAsset, PackScene, PackSceneInstance,
        pack_asset_from_mesh,
    },
    scene::{
        ExclusionZone, MAX_SCENE_ASSETS, MAX_SCENE_INSTANCES, ScatterOptions, SceneAsset,
        SceneGraph, SceneInstance, export_scene_glb, quat_from_euler_deg, quat_to_matrix_col_major,
        sample_surface_height, scatter_on_surface, scene_bounds, verify_scene_glb,
    },
    world_compiler::{
        HlodOptions, NavMeshBakeOptions, bake_chunk_hlod, bake_navmesh, bake_trimesh_bvh,
    },
};
use mold_runtime::{MOLDPAK_FLAG_WORLD_PHYSICS_NAV, WorldPhysicsNav};
use std::{
    f64::consts::{PI, TAU},
    path::Path,
};

const MAX_SCATTER_LAYERS: usize = 16;
const INSTANCES_PREVIEW_LIMIT: usize = 32;
const MAX_HEIGHTFIELD_DIVISIONS: u32 = 32;

pub(super) fn is_scene_tool(name: &str) -> bool {
    name == "build_scene"
}

fn material_schema() -> Value {
    json!({
        "type": "object",
        "description": "Optional inline PBR material applied to material slot 0 of this prototype.",
        "properties": {
            "name": {
                "type": "string",
                "description": "Optional material name."
            },
            "base_color": {
                "type": "array",
                "items": { "type": "number", "minimum": 0.0, "maximum": 1.0 },
                "minItems": 3,
                "maxItems": 4,
                "default": [0.8, 0.8, 0.8, 1.0],
                "description": "Linear [r, g, b] or [r, g, b, a] base color factor in 0..=1."
            },
            "metallic": {
                "type": "number",
                "minimum": 0.0,
                "maximum": 1.0,
                "default": 0.0
            },
            "roughness": {
                "type": "number",
                "minimum": 0.0,
                "maximum": 1.0,
                "default": 0.5
            },
            "emissive": {
                "type": "array",
                "items": { "type": "number", "minimum": 0.0, "maximum": 1.0 },
                "minItems": 3,
                "maxItems": 3,
                "default": [0.0, 0.0, 0.0],
                "description": "Linear [r, g, b] emissive factor in 0..=1."
            }
        },
        "additionalProperties": false
    })
}

fn primitive_schema() -> Value {
    json!({
        "type": "object",
        "description": "Primitive specification; required when source='primitive'.",
        "properties": {
            "kind": { "type": "string", "enum": ["box", "cylinder", "sphere", "cone"] },
            "size": {
                "type": "array",
                "items": { "type": "number" },
                "minItems": 3,
                "maxItems": 3,
                "description": "[x, y, z] dimensions for box."
            },
            "radius": { "type": "number", "exclusiveMinimum": 0.0, "description": "Radius for cylinder, sphere, or cone." },
            "height": { "type": "number", "exclusiveMinimum": 0.0, "description": "Height for cylinder or cone." },
            "segments": { "type": "integer", "minimum": 3, "maximum": 64 },
            "rings": { "type": "integer", "minimum": 2, "maximum": 63, "description": "Latitude rings for sphere." }
        },
        "required": ["kind"],
        "additionalProperties": false
    })
}

fn heightfield_schema() -> Value {
    json!({
        "type": "object",
        "description": "Deterministic rolling terrain heightfield specification; required when source='heightfield'.",
        "properties": {
            "size_x": { "type": "number", "exclusiveMinimum": 0.0, "description": "Terrain X extent." },
            "size_y": { "type": "number", "exclusiveMinimum": 0.0, "description": "Terrain Y extent." },
            "cols": { "type": "integer", "minimum": 1, "maximum": MAX_HEIGHTFIELD_DIVISIONS, "description": "X grid cell divisions (1..=32)." },
            "rows": { "type": "integer", "minimum": 1, "maximum": MAX_HEIGHTFIELD_DIVISIONS, "description": "Y grid cell divisions (1..=32)." },
            "amplitude": { "type": "number", "default": 1.2, "description": "Rolling hill elevation amplitude (0 for flat terrain)." },
            "frequency": { "type": "number", "exclusiveMinimum": 0.0, "default": 1.0, "description": "Spatial frequency multiplier." },
            "seed": { "type": "integer", "minimum": 0, "default": 0, "description": "Deterministic PRNG seed for terrain wave phases." },
            "thickness": { "type": "number", "exclusiveMinimum": 0.0, "description": "Optional solid base slab thickness below the lowest terrain height." }
        },
        "required": ["size_x", "size_y", "cols", "rows"],
        "additionalProperties": false
    })
}

fn asset_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "name": {
                "type": "string",
                "description": "Unique prototype name (1..=128 non-control characters)."
            },
            "source": {
                "type": "string",
                "enum": ["current", "checkpoint", "primitive", "heightfield"],
                "description": "Geometry source for this scene asset prototype."
            },
            "checkpoint_path": {
                "type": "string",
                "description": "Path to a GEOMBIN1 binary checkpoint (.gbin); required when source='checkpoint'."
            },
            "primitive": primitive_schema(),
            "heightfield": heightfield_schema(),
            "material": material_schema()
        },
        "required": ["name", "source"],
        "additionalProperties": false
    })
}

fn placement_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "name": {
                "type": "string",
                "description": "Unique instance name (1..=128 non-control characters)."
            },
            "asset": {
                "type": "string",
                "description": "Prototype name defined in 'assets'."
            },
            "layer": {
                "type": "string",
                "default": "placed",
                "description": "Logical scene layer name (default 'placed')."
            },
            "translation": {
                "type": "array",
                "items": { "type": "number" },
                "minItems": 3,
                "maxItems": 3,
                "description": "World-space translation [x, y, z] (mutually exclusive with 'drop_on_terrain_xy')."
            },
            "drop_on_terrain_xy": {
                "type": "array",
                "items": { "type": "number" },
                "minItems": 2,
                "maxItems": 2,
                "description": "World XY coordinates [x, y] to ray-drop onto 'terrain_asset' at [x, y, hit_z - sink_offset]."
            },
            "rotation_deg": {
                "type": "array",
                "items": { "type": "number" },
                "minItems": 3,
                "maxItems": 3,
                "default": [0.0, 0.0, 0.0],
                "description": "XYZ Euler rotation in degrees [rx, ry, rz]."
            },
            "scale": {
                "description": "Uniform positive scale number or [sx, sy, sz] array (default [1, 1, 1]).",
                "oneOf": [
                    { "type": "number", "exclusiveMinimum": 0.0 },
                    { "type": "array", "items": { "type": "number", "exclusiveMinimum": 0.0 }, "minItems": 3, "maxItems": 3 }
                ]
            },
            "sink_offset": {
                "type": "number",
                "default": 0.0,
                "description": "Vertical offset subtracted from Z when placing/dropping onto terrain."
            }
        },
        "required": ["name", "asset"],
        "additionalProperties": false
    })
}

fn exclusion_zone_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "kind": {
                "type": "string",
                "enum": ["circle", "box"],
                "description": "Exclusion zone shape in XY."
            },
            "center": {
                "type": "array",
                "items": { "type": "number" },
                "minItems": 2,
                "maxItems": 2,
                "description": "Circle center [x, y]; required when kind='circle'."
            },
            "radius": {
                "type": "number",
                "exclusiveMinimum": 0.0,
                "description": "Positive circle radius; required when kind='circle'."
            },
            "min": {
                "type": "array",
                "items": { "type": "number" },
                "minItems": 2,
                "maxItems": 2,
                "description": "Box minimum [x, y]; required when kind='box'."
            },
            "max": {
                "type": "array",
                "items": { "type": "number" },
                "minItems": 2,
                "maxItems": 2,
                "description": "Box maximum [x, y]; required when kind='box'."
            }
        },
        "required": ["kind"],
        "additionalProperties": false
    })
}

fn scatter_region_schema() -> Value {
    json!({
        "type": "object",
        "description": "Optional XY bounding box { min: [x, y], max: [x, y] } restricting scatter.",
        "properties": {
            "min": {
                "type": "array",
                "items": { "type": "number" },
                "minItems": 2,
                "maxItems": 2
            },
            "max": {
                "type": "array",
                "items": { "type": "number" },
                "minItems": 2,
                "maxItems": 2
            }
        },
        "required": ["min", "max"],
        "additionalProperties": false
    })
}

fn scatter_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "layer": {
                "type": "string",
                "description": "Logical layer name and instance prefix for this scatter pass."
            },
            "asset": {
                "type": "string",
                "description": "Prototype name defined in 'assets' to scatter."
            },
            "seed": { "type": "integer", "minimum": 0, "default": 42 },
            "min_spacing": { "type": "number", "exclusiveMinimum": 0.0, "default": 2.0 },
            "max_instances": { "type": "integer", "minimum": 1, "maximum": 2048, "default": 64 },
            "region": scatter_region_schema(),
            "min_height": { "type": "number" },
            "max_height": { "type": "number" },
            "max_slope_deg": { "type": "number", "minimum": 0.0, "maximum": 90.0, "default": 35.0 },
            "align_to_normal": { "type": "number", "minimum": 0.0, "maximum": 1.0, "default": 0.25 },
            "yaw_range_deg": {
                "type": "array",
                "items": { "type": "number" },
                "minItems": 2,
                "maxItems": 2,
                "default": [0.0, 360.0]
            },
            "scale_range": {
                "type": "array",
                "items": { "type": "number", "exclusiveMinimum": 0.0 },
                "minItems": 2,
                "maxItems": 2,
                "default": [0.85, 1.15]
            },
            "sink_offset": { "type": "number", "default": 0.0 }
        },
        "required": ["layer", "asset"],
        "additionalProperties": false
    })
}

fn build_scene_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "name": {
                "type": "string",
                "default": "scene",
                "description": "Root scene name (default 'scene')."
            },
            "scene_name": {
                "type": "string",
                "description": "Optional scene name (defaults to 'name' or 'scene'; used as the PackScene name for export_moldpack_path)."
            },
            "assets": {
                "type": "array",
                "minItems": 1,
                "maxItems": MAX_SCENE_ASSETS,
                "description": "1..=64 uniquely named reusable scene asset prototypes.",
                "items": asset_schema()
            },
            "terrain_asset": {
                "type": "string",
                "description": "Optional asset name used as the grounding/scatter surface. Auto-places a 'terrain' instance at origin if not explicitly placed."
            },
            "placements": {
                "type": "array",
                "maxItems": MAX_SCENE_INSTANCES,
                "description": "Optional explicit asset instances with translation or terrain ray-drop placement.",
                "items": placement_schema()
            },
            "exclusion_zones": {
                "type": "array",
                "description": "Optional XY circle or box zones where procedural scatters will not place instances.",
                "items": exclusion_zone_schema()
            },
            "auto_exclude_placed_radius": {
                "type": "number",
                "minimum": 0.0,
                "default": 0.0,
                "description": "When > 0, automatically adds a circular exclusion zone around every non-terrain explicit placement's XY position."
            },
            "scatters": {
                "type": "array",
                "maxItems": MAX_SCATTER_LAYERS,
                "description": "Optional 0..=16 deterministic Bridson Poisson-disk scatter layers grounded to 'terrain_asset'.",
                "items": scatter_schema()
            },
            "export_glb_path": {
                "type": "string",
                "description": "Optional file path to export a verified deduplicated instanced glTF 2.0 (.glb) scene."
            },
            "export_moldpack_path": {
                "type": "string",
                "description": "Optional file path to export a verified indexed MOLDPAK1 binary scene container with all referenced prototypes and placed instances."
            },
            "bake_navmesh": {
                "type": "boolean",
                "default": false,
                "description": "Bake a Recast-style Z-up convex-polygon NavMesh from the composed scene and embed it in MOLDPAK1 (MOLDPAK_FLAG_WORLD_PHYSICS_NAV)."
            },
            "bake_trimesh_bvh": {
                "type": "boolean",
                "default": false,
                "description": "Bake a flat SAH-BVH2 static TrimeshBvh physics collider from the composed scene and embed it in MOLDPAK1."
            },
            "bake_chunk_hlod": {
                "type": "boolean",
                "default": false,
                "description": "Merge and QEM-simplify composed scene instances into a single-draw-call chunk HLOD."
            },
            "navmesh_cell_size": {
                "type": "number",
                "exclusiveMinimum": 0.0,
                "default": 0.5,
                "description": "Horizontal voxel cell size in world units for bake_navmesh (default 0.5)."
            },
            "hlod_target_triangles": {
                "type": "integer",
                "minimum": 4,
                "default": 256,
                "description": "Target maximum triangle count for bake_chunk_hlod (default 256)."
            }
        },
        "required": ["assets"],
        "additionalProperties": false
    })
}

fn transform_point_trs(
    p: [f32; 3],
    translation: [f32; 3],
    q: [f32; 4],
    scale: [f32; 3],
) -> [f32; 3] {
    let sx = f64::from(p[0]) * f64::from(scale[0]);
    let sy = f64::from(p[1]) * f64::from(scale[1]);
    let sz = f64::from(p[2]) * f64::from(scale[2]);
    let [qx, qy, qz, qw] = q.map(f64::from);
    // Rotate [sx, sy, sz] by unit quaternion q.
    let tx = 2.0 * (qy * sz - qz * sy);
    let ty = 2.0 * (qz * sx - qx * sz);
    let tz = 2.0 * (qx * sy - qy * sx);
    let rx = sx + qw * tx + (qy * tz - qz * ty);
    let ry = sy + qw * ty + (qz * tx - qx * tz);
    let rz = sz + qw * tz + (qx * ty - qy * tx);
    [
        (rx + f64::from(translation[0])) as f32,
        (ry + f64::from(translation[1])) as f32,
        (rz + f64::from(translation[2])) as f32,
    ]
}

fn quat_to_rotation_mat3(q: [f32; 4]) -> [[f32; 3]; 3] {
    let [x, y, z, w] = q.map(f64::from);
    let norm = (x * x + y * y + z * z + w * w).sqrt();
    let (x, y, z, w) = if norm > 1e-12 && norm.is_finite() {
        (x / norm, y / norm, z / norm, w / norm)
    } else {
        (0.0, 0.0, 0.0, 1.0)
    };
    let xx = x * x;
    let yy = y * y;
    let zz = z * z;
    let xy = x * y;
    let xz = x * z;
    let yz = y * z;
    let wx = w * x;
    let wy = w * y;
    let wz = w * z;
    [
        [
            (1.0 - 2.0 * (yy + zz)) as f32,
            (2.0 * (xy - wz)) as f32,
            (2.0 * (xz + wy)) as f32,
        ],
        [
            (2.0 * (xy + wz)) as f32,
            (1.0 - 2.0 * (xx + zz)) as f32,
            (2.0 * (yz - wx)) as f32,
        ],
        [
            (2.0 * (xz - wy)) as f32,
            (2.0 * (yz + wx)) as f32,
            (1.0 - 2.0 * (xx + yy)) as f32,
        ],
    ]
}

fn merge_scene_instances_to_polymesh(graph: &SceneGraph) -> PolyMesh {
    let mut merged = PolyMesh::default();
    let mut next_vid = 1u64;
    let mut next_fid = 1u64;
    for inst in &graph.instances {
        let Some(asset) = graph.assets.get(&inst.asset) else {
            continue;
        };
        let mut vmap = BTreeMap::new();
        for (&old_vid, &p) in &asset.mesh.vertices {
            let new_vid = mesh_model::VertexId(next_vid);
            next_vid += 1;
            vmap.insert(old_vid, new_vid);
            merged.vertices.insert(
                new_vid,
                transform_point_trs(p, inst.translation, inst.rotation_quat, inst.scale),
            );
        }
        for face in asset.mesh.faces.values() {
            let new_fid = mesh_model::FaceId(next_fid);
            next_fid += 1;
            let mut cloned = face.clone();
            cloned.vertices = face.vertices.iter().map(|v| vmap[v]).collect();
            merged.faces.insert(new_fid, cloned);
        }
    }
    merged.next_id = next_vid.max(next_fid);
    merged
}

pub(super) fn definitions() -> Vec<Value> {
    vec![tool_def(
        "build_scene",
        "Compose an instanced multi-asset 3D scene from 1..=64 reusable prototypes (current mesh, GEOMBIN1 .gbin checkpoints, primitives, or procedural rolling heightfield terrain) with optional inline PBR materials, explicit placements or terrain ray-drop grounding, XY exclusion zones, 0..=16 deterministic Bridson Poisson-disk scatter layers, live render_preview(source='scene') caching, and optional verified deduplicated instanced GLB and/or indexed MOLDPAK1 export.",
        build_scene_schema(),
        false,
    )]
}

fn validate_scene_name(name: &str, label: &str) -> Result<()> {
    if name.is_empty() || name.len() > 128 || name.chars().any(char::is_control) {
        return Err(
            format!("build_scene {label} {name:?} must be 1..=128 non-control characters").into(),
        );
    }
    Ok(())
}

fn splitmix64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

fn phase_from_seed(seed: u64, salt: u64) -> f64 {
    let bits = splitmix64(seed.wrapping_add(salt.wrapping_mul(0x9E37_79B9_7F4A_7C15)));
    let unit = (bits >> 11) as f64 / ((1u64 << 53) as f64);
    unit * TAU
}

fn parse_unit_f32_field(obj: &Map<String, Value>, key: &str, default: f64) -> Result<f32> {
    let val = optional_f64(obj, key)?.unwrap_or(default);
    if !(0.0..=1.0).contains(&val) {
        return Err(format!("build_scene material.{key} must be in 0.0..=1.0 (got {val})").into());
    }
    Ok(val as f32)
}

fn parse_inline_material(obj: &Map<String, Value>, asset_name: &str) -> Result<Material> {
    let name = match optional_str(obj, "name")? {
        Some(raw) => {
            let trimmed = raw.trim();
            validate_scene_name(trimmed, "material name")?;
            Some(trimmed.to_owned())
        }
        None => Some(format!("{asset_name}_mat")),
    };

    let base_color: [f32; 4] = match obj.get("base_color") {
        None | Some(Value::Null) => [0.8, 0.8, 0.8, 1.0],
        Some(v) => {
            let arr: Vec<f64> = serde_json::from_value(v.clone()).map_err(|e| {
                format!("build_scene asset {asset_name:?} material.base_color must be [r,g,b] or [r,g,b,a]: {e}")
            })?;
            if !matches!(arr.len(), 3 | 4) {
                return Err(format!(
                    "build_scene asset {asset_name:?} material.base_color must have 3 or 4 components"
                )
                .into());
            }
            if arr
                .iter()
                .any(|x| !x.is_finite() || !(0.0..=1.0).contains(x))
            {
                return Err(format!(
                    "build_scene asset {asset_name:?} material.base_color components must be finite in 0..=1"
                )
                .into());
            }
            [
                arr[0] as f32,
                arr[1] as f32,
                arr[2] as f32,
                arr.get(3).copied().unwrap_or(1.0) as f32,
            ]
        }
    };

    let metallic = parse_unit_f32_field(obj, "metallic", 0.0)?;
    let roughness = parse_unit_f32_field(obj, "roughness", 0.5)?;

    let emissive_factor: [f32; 3] = match obj.get("emissive") {
        None | Some(Value::Null) => [0.0, 0.0, 0.0],
        Some(v) => {
            let arr: [f64; 3] = serde_json::from_value(v.clone()).map_err(|e| {
                format!("build_scene asset {asset_name:?} material.emissive must be [r,g,b]: {e}")
            })?;
            if arr
                .iter()
                .any(|x| !x.is_finite() || !(0.0..=1.0).contains(x))
            {
                return Err(format!(
                    "build_scene asset {asset_name:?} material.emissive components must be finite in 0..=1"
                )
                .into());
            }
            [arr[0] as f32, arr[1] as f32, arr[2] as f32]
        }
    };

    Ok(Material {
        base_color,
        metallic,
        roughness,
        name,
        emissive_factor,
        ..Material::default()
    })
}

fn build_scene_primitive(prim: &Map<String, Value>) -> Result<PolyMesh> {
    let kind = require_str(prim, "kind")?;
    let primitive = match kind {
        "box" => {
            let size: [f32; 3] = match prim.get("size") {
                None | Some(Value::Null) => [1.0, 1.0, 1.0],
                Some(v) => serde_json::from_value(v.clone())
                    .map_err(|e| format!("primitive.size invalid: {e}"))?,
            };
            Primitive::Box { size }
        }
        "cylinder" => Primitive::Cylinder {
            radius: require_f32(prim, "radius")?,
            height: require_f32(prim, "height")?,
            segments: optional_u32(prim, "segments")?.unwrap_or(24),
        },
        "sphere" => Primitive::Sphere {
            radius: require_f32(prim, "radius")?,
            segments: optional_u32(prim, "segments")?.unwrap_or(16),
            rings: optional_u32(prim, "rings")?.unwrap_or(10),
        },
        "cone" => Primitive::Cone {
            radius: require_f32(prim, "radius")?,
            height: require_f32(prim, "height")?,
            segments: optional_u32(prim, "segments")?.unwrap_or(24),
        },
        other => {
            return Err(format!(
                "unsupported build_scene primitive kind {other:?}; expected box, cylinder, sphere, or cone"
            )
            .into());
        }
    };
    let (_plan, mesh) =
        mesh_model::plan_and_evaluate(&PolyMesh::default(), &Operation::Primitive(primitive))?;
    Ok(mesh)
}

fn build_scene_heightfield(hf: &Map<String, Value>) -> Result<PolyMesh> {
    let size_x_f64 = require_f64(hf, "size_x")?;
    let size_y_f64 = require_f64(hf, "size_y")?;
    if size_x_f64 <= 0.0 || size_y_f64 <= 0.0 {
        return Err("build_scene heightfield 'size_x' and 'size_y' must be positive".into());
    }
    let size = [size_x_f64 as f32, size_y_f64 as f32];
    if !size[0].is_finite() || !size[1].is_finite() {
        return Err("build_scene heightfield size exceeds finite f32 range".into());
    }

    let cols = optional_u32(hf, "cols")?
        .ok_or("build_scene heightfield requires integer 'cols' (1..=32)")?;
    let rows = optional_u32(hf, "rows")?
        .ok_or("build_scene heightfield requires integer 'rows' (1..=32)")?;
    if !(1..=MAX_HEIGHTFIELD_DIVISIONS).contains(&cols)
        || !(1..=MAX_HEIGHTFIELD_DIVISIONS).contains(&rows)
    {
        return Err(format!(
            "build_scene heightfield 'cols' and 'rows' must be in 1..={MAX_HEIGHTFIELD_DIVISIONS}"
        )
        .into());
    }

    let amplitude = optional_f64(hf, "amplitude")?.unwrap_or(1.2);
    let frequency = optional_f64(hf, "frequency")?.unwrap_or(1.0);
    if frequency <= 0.0 {
        return Err("build_scene heightfield 'frequency' must be positive".into());
    }
    let seed = optional_u64(hf, "seed")?.unwrap_or(0);
    let thickness = optional_f64(hf, "thickness")?;
    if let Some(t) = thickness
        && t <= 0.0
    {
        return Err("build_scene heightfield 'thickness' must be positive".into());
    }

    let p0 = phase_from_seed(seed, 1);
    let p1 = phase_from_seed(seed, 2);
    let p2 = phase_from_seed(seed, 3);
    let p3 = phase_from_seed(seed, 4);

    let nx = cols as usize;
    let ny = rows as usize;
    let mut heights = Vec::with_capacity((nx + 1) * (ny + 1));
    let mut min_height = f32::INFINITY;
    for y in 0..=ny {
        let v = y as f64 / ny as f64;
        for x in 0..=nx {
            let u = x as f64 / nx as f64;
            let h_f64 = amplitude
                * (0.55 * (u * frequency * TAU + p0).sin() * (v * frequency * PI + p1).sin()
                    + 0.30 * ((2.0 * u + v) * frequency * PI + p2).cos()
                    + 0.15 * (v * frequency * TAU + p3).cos());
            let h = h_f64 as f32;
            if !h.is_finite() {
                return Err("build_scene heightfield generated non-finite elevation".into());
            }
            min_height = min_height.min(h);
            heights.push(h);
        }
    }

    let base = match thickness {
        Some(t) => {
            let b = (f64::from(min_height) - t) as f32;
            if !b.is_finite() || b >= min_height {
                return Err(
                    "build_scene heightfield 'thickness' must place base strictly below terrain"
                        .into(),
                );
            }
            Some(b)
        }
        None => None,
    };

    let op = Operation::Game(GameOperation::Create {
        surface: Surface::Heightfield {
            size,
            divisions: [cols, rows],
            heights,
            diagonal: HeightfieldDiagonal::SouthwestNortheast,
            base,
        },
        origin: [0.0, 0.0, 0.0],
        material: 0,
    });
    let (_plan, mesh) = mesh_model::plan_and_evaluate(&PolyMesh::default(), &op)?;
    Ok(mesh)
}

#[derive(Clone, Debug, Default)]
struct ScenePrototypeExtras {
    embedded_textures: BTreeMap<String, Vec<u8>>,
    lods: Vec<(usize, PolyMesh, f32, f32)>,
    colliders: Vec<(String, String, PolyMesh)>,
    skin: Option<mesh_model::character_skin::Definition>,
}

type ParsedSceneAssets = (
    BTreeMap<String, SceneAsset>,
    BTreeMap<String, ScenePrototypeExtras>,
);

fn parse_scene_assets(session: &Session, args: &Map<String, Value>) -> Result<ParsedSceneAssets> {
    let assets_arr = args
        .get("assets")
        .and_then(Value::as_array)
        .ok_or("build_scene requires a non-empty 'assets' array of 1..=64 prototype objects")?;
    if assets_arr.is_empty() || assets_arr.len() > MAX_SCENE_ASSETS {
        return Err(format!(
            "build_scene 'assets' requires 1..={MAX_SCENE_ASSETS} entries (got {})",
            assets_arr.len()
        )
        .into());
    }

    let mut assets = BTreeMap::new();
    let mut extras_map = BTreeMap::new();
    for (idx, item) in assets_arr.iter().enumerate() {
        let obj = item
            .as_object()
            .ok_or_else(|| format!("build_scene assets[{idx}] must be an object"))?;
        let asset_name = require_str(obj, "name")?;
        validate_scene_name(asset_name, "asset name")?;
        if assets.contains_key(asset_name) {
            return Err(format!("build_scene duplicate asset name {asset_name:?}").into());
        }
        let source = require_str(obj, "source")?;
        let (mesh, mut materials, extras) = match source {
            "current" => {
                require_ordinary_mode(session, "build_scene(source='current')")?;
                let active = session.document.mesh();
                if active.faces.is_empty() || active.vertices.is_empty() {
                    return Err(format!(
                        "build_scene asset {asset_name:?} with source='current' requires a non-empty active mesh"
                    )
                    .into());
                }
                let lods = session
                    .lods
                    .iter()
                    .map(|lod| {
                        (
                            lod.level,
                            lod.mesh.clone(),
                            lod.max_distance_error,
                            lod.max_normal_error_deg,
                        )
                    })
                    .collect();
                let colliders = session
                    .colliders
                    .iter()
                    .map(|col| (col.name.clone(), col.kind.clone(), col.mesh.clone()))
                    .collect();
                let extras = ScenePrototypeExtras {
                    embedded_textures: session.embedded_textures.clone(),
                    lods,
                    colliders,
                    skin: session.character_skin.clone(),
                };
                (active.clone(), session.materials.clone(), extras)
            }
            "checkpoint" => {
                let raw_path = require_str(obj, "checkpoint_path")?.trim();
                if raw_path.is_empty() {
                    return Err(format!(
                        "build_scene asset {asset_name:?} requires a non-empty 'checkpoint_path'"
                    )
                    .into());
                }
                let bytes = std::fs::read(raw_path).map_err(|e| {
                    format!(
                        "build_scene asset {asset_name:?} failed to read checkpoint {raw_path:?}: {e}"
                    )
                })?;
                let doc = mesh_document::Document::from_binary(&bytes).map_err(|e| {
                    format!(
                        "build_scene asset {asset_name:?} failed to decode GEOMBIN1 checkpoint {raw_path:?}: {e}"
                    )
                })?;
                let loaded = doc.mesh();
                if loaded.faces.is_empty() || loaded.vertices.is_empty() {
                    return Err(format!(
                        "build_scene asset {asset_name:?} checkpoint {raw_path:?} contains an empty mesh"
                    )
                    .into());
                }
                (
                    loaded.clone(),
                    BTreeMap::new(),
                    ScenePrototypeExtras::default(),
                )
            }
            "primitive" => {
                let prim_obj = obj
                    .get("primitive")
                    .and_then(Value::as_object)
                    .ok_or_else(|| {
                        format!(
                            "build_scene asset {asset_name:?} with source='primitive' requires a 'primitive' object"
                        )
                    })?;
                (
                    build_scene_primitive(prim_obj)?,
                    BTreeMap::new(),
                    ScenePrototypeExtras::default(),
                )
            }
            "heightfield" => {
                let hf_obj = obj
                    .get("heightfield")
                    .and_then(Value::as_object)
                    .ok_or_else(|| {
                        format!(
                            "build_scene asset {asset_name:?} with source='heightfield' requires a 'heightfield' object"
                        )
                    })?;
                (
                    build_scene_heightfield(hf_obj)?,
                    BTreeMap::new(),
                    ScenePrototypeExtras::default(),
                )
            }
            other => {
                return Err(format!(
                    "build_scene asset {asset_name:?} has invalid source {other:?}; expected \"current\", \"checkpoint\", \"primitive\", or \"heightfield\""
                )
                .into());
            }
        };

        if let Some(mat_val) = obj.get("material").filter(|v| !v.is_null()) {
            let mat_obj = mat_val.as_object().ok_or_else(|| {
                format!("build_scene asset {asset_name:?} 'material' must be an object")
            })?;
            let mat = parse_inline_material(mat_obj, asset_name)?;
            materials.insert(0, mat);
        }

        mesh_model::validate(&mesh)?;
        assets.insert(asset_name.to_owned(), SceneAsset { mesh, materials });
        extras_map.insert(asset_name.to_owned(), extras);
    }

    Ok((assets, extras_map))
}

fn parse_vec2_f32_checked(obj: &Map<String, Value>, key: &str) -> Result<Option<[f32; 2]>> {
    match optional_vec2_f32(obj, key)? {
        None => Ok(None),
        Some(v) => {
            if !v[0].is_finite() || !v[1].is_finite() {
                return Err(format!("field {key:?} exceeds finite f32 range").into());
            }
            Ok(Some(v))
        }
    }
}

fn require_vec2_f32_checked(obj: &Map<String, Value>, key: &str) -> Result<[f32; 2]> {
    parse_vec2_f32_checked(obj, key)?
        .ok_or_else(|| format!("missing required [x, y] field {key:?}").into())
}

fn parse_scale_arg(obj: &Map<String, Value>, inst_name: &str) -> Result<[f32; 3]> {
    let Some(scale_val) = obj.get("scale").filter(|v| !v.is_null()) else {
        return Ok([1.0, 1.0, 1.0]);
    };
    let factors: [f64; 3] = if let Some(s) = scale_val.as_f64() {
        [s, s, s]
    } else {
        serde_json::from_value(scale_val.clone()).map_err(|e| {
            format!(
                "build_scene placement {inst_name:?} 'scale' must be a number or [sx, sy, sz]: {e}"
            )
        })?
    };
    if factors.iter().any(|&s| !s.is_finite() || s <= 0.0) {
        return Err(format!(
            "build_scene placement {inst_name:?} 'scale' must be finite and positive"
        )
        .into());
    }
    let out = to_f32_vec3(factors, "placement scale")?;
    if out.iter().any(|&s| s <= 0.0) {
        return Err(format!(
            "build_scene placement {inst_name:?} 'scale' underflowed to non-positive f32"
        )
        .into());
    }
    Ok(out)
}

fn parse_scene_placements(
    args: &Map<String, Value>,
    assets: &BTreeMap<String, SceneAsset>,
    terrain_asset: Option<&str>,
) -> Result<Vec<SceneInstance>> {
    let Some(placements_val) = args.get("placements").filter(|v| !v.is_null()) else {
        return Ok(Vec::new());
    };
    let placements_arr = placements_val
        .as_array()
        .ok_or("build_scene 'placements' must be an array of placement objects")?;
    if placements_arr.len() > MAX_SCENE_INSTANCES {
        return Err(format!(
            "build_scene 'placements' exceeds maximum {MAX_SCENE_INSTANCES} instances"
        )
        .into());
    }

    let mut seen_names = BTreeSet::new();
    let mut out = Vec::with_capacity(placements_arr.len());

    for (idx, item) in placements_arr.iter().enumerate() {
        let obj = item
            .as_object()
            .ok_or_else(|| format!("build_scene placements[{idx}] must be an object"))?;
        let inst_name = require_str(obj, "name")?;
        validate_scene_name(inst_name, "placement name")?;
        if !seen_names.insert(inst_name.to_owned()) {
            return Err(format!("build_scene duplicate placement name {inst_name:?}").into());
        }

        let asset_name = require_str(obj, "asset")?;
        if !assets.contains_key(asset_name) {
            return Err(format!(
                "build_scene placement {inst_name:?} references unknown asset {asset_name:?}"
            )
            .into());
        }

        let layer = optional_str(obj, "layer")?.unwrap_or("placed");
        validate_scene_name(layer, "placement layer")?;

        let trans_opt = optional_vec3_f64(obj, "translation")?;
        let drop_opt = parse_vec2_f32_checked(obj, "drop_on_terrain_xy")?;
        if trans_opt.is_some() && drop_opt.is_some() {
            return Err(format!(
                "build_scene placement {inst_name:?} cannot specify both 'translation' and 'drop_on_terrain_xy'"
            )
            .into());
        }

        let sink_offset = optional_f64(obj, "sink_offset")?.unwrap_or(0.0);
        let translation = if let Some(xy) = drop_opt {
            let terrain_name = terrain_asset.ok_or_else(|| {
                format!(
                    "build_scene placement {inst_name:?} uses 'drop_on_terrain_xy' which requires 'terrain_asset' to be set"
                )
            })?;
            let terrain_mesh = &assets[terrain_name].mesh;
            let Some((hit_z, _normal)) = sample_surface_height(terrain_mesh, xy)? else {
                return Err(format!(
                    "build_scene placement {inst_name:?} drop_on_terrain_xy {xy:?} missed terrain surface {terrain_name:?}"
                )
                .into());
            };
            let z = (f64::from(hit_z) - sink_offset) as f32;
            if !z.is_finite() {
                return Err(format!(
                    "build_scene placement {inst_name:?} grounded Z coordinate exceeds f32 range"
                )
                .into());
            }
            [xy[0], xy[1], z]
        } else {
            let raw = trans_opt.unwrap_or([0.0, 0.0, 0.0]);
            to_f32_vec3(
                [raw[0], raw[1], raw[2] - sink_offset],
                "placement translation",
            )?
        };

        let rotation_deg = optional_vec3_f64(obj, "rotation_deg")?.unwrap_or([0.0, 0.0, 0.0]);
        let rotation_quat = quat_from_euler_deg(rotation_deg);
        let scale = parse_scale_arg(obj, inst_name)?;

        out.push(SceneInstance {
            name: inst_name.to_owned(),
            asset: asset_name.to_owned(),
            layer: layer.to_owned(),
            translation,
            rotation_quat,
            scale,
        });
    }

    Ok(out)
}

fn parse_exclusion_zones(args: &Map<String, Value>) -> Result<Vec<ExclusionZone>> {
    let Some(zones_val) = args.get("exclusion_zones").filter(|v| !v.is_null()) else {
        return Ok(Vec::new());
    };
    let zones_arr = zones_val
        .as_array()
        .ok_or("build_scene 'exclusion_zones' must be an array")?;
    let mut zones = Vec::with_capacity(zones_arr.len());
    for (idx, item) in zones_arr.iter().enumerate() {
        let obj = item
            .as_object()
            .ok_or_else(|| format!("build_scene exclusion_zones[{idx}] must be an object"))?;
        let kind = require_str(obj, "kind")?;
        let zone = match kind {
            "circle" => {
                let center = require_vec2_f32_checked(obj, "center")?;
                let radius_f64 = require_f64(obj, "radius")?;
                let radius = radius_f64 as f32;
                if radius_f64 <= 0.0 || !radius.is_finite() || radius <= 0.0 {
                    return Err(format!(
                        "build_scene exclusion_zones[{idx}] circle 'radius' must be finite and positive"
                    )
                    .into());
                }
                ExclusionZone::Circle { center, radius }
            }
            "box" => {
                let min = require_vec2_f32_checked(obj, "min")?;
                let max = require_vec2_f32_checked(obj, "max")?;
                if min[0] >= max[0] || min[1] >= max[1] {
                    return Err(format!(
                        "build_scene exclusion_zones[{idx}] box requires min < max on both X and Y"
                    )
                    .into());
                }
                ExclusionZone::Box { min, max }
            }
            other => {
                return Err(format!(
                    "build_scene exclusion_zones[{idx}] has invalid kind {other:?}; expected \"circle\" or \"box\""
                )
                .into());
            }
        };
        zones.push(zone);
    }
    Ok(zones)
}

fn parse_scatter_options(
    obj: &Map<String, Value>,
    exclusion_zones: Vec<ExclusionZone>,
) -> Result<ScatterOptions> {
    let mut opts = ScatterOptions {
        exclusion_zones,
        ..ScatterOptions::default()
    };

    if let Some(seed) = optional_u64(obj, "seed")? {
        opts.seed = seed;
    }
    if let Some(spacing) = optional_f64(obj, "min_spacing")? {
        let s = spacing as f32;
        if !s.is_finite() || s <= 0.0 {
            return Err("build_scene scatter 'min_spacing' must be finite and positive".into());
        }
        opts.min_spacing = s;
    }
    if let Some(max_inst) = optional_u64(obj, "max_instances")? {
        opts.max_instances = usize::try_from(max_inst)
            .map_err(|_| "build_scene scatter 'max_instances' exceeds platform usize")?;
    }
    if let Some(reg_val) = obj.get("region").filter(|v| !v.is_null()) {
        let reg_obj = reg_val
            .as_object()
            .ok_or("build_scene scatter 'region' must be an object { min: [x,y], max: [x,y] }")?;
        let min = require_vec2_f32_checked(reg_obj, "min")?;
        let max = require_vec2_f32_checked(reg_obj, "max")?;
        opts.region = Some((min, max));
    }
    if let Some(lo) = optional_f64(obj, "min_height")? {
        let v = lo as f32;
        if !v.is_finite() {
            return Err("build_scene scatter 'min_height' exceeds finite f32 range".into());
        }
        opts.min_height = Some(v);
    }
    if let Some(hi) = optional_f64(obj, "max_height")? {
        let v = hi as f32;
        if !v.is_finite() {
            return Err("build_scene scatter 'max_height' exceeds finite f32 range".into());
        }
        opts.max_height = Some(v);
    }
    if let Some(slope) = optional_f64(obj, "max_slope_deg")? {
        opts.max_slope_deg = slope as f32;
    }
    if let Some(align) = optional_f64(obj, "align_to_normal")? {
        opts.align_to_normal = align as f32;
    }
    if let Some(yaw) = parse_vec2_f32_checked(obj, "yaw_range_deg")? {
        opts.yaw_range_deg = yaw;
    }
    if let Some(scale) = parse_vec2_f32_checked(obj, "scale_range")? {
        opts.scale_range = scale;
    }
    if let Some(sink) = optional_f64(obj, "sink_offset")? {
        let v = sink as f32;
        if !v.is_finite() {
            return Err("build_scene scatter 'sink_offset' exceeds finite f32 range".into());
        }
        opts.sink_offset = v;
    }

    Ok(opts)
}

fn push_unique_instance(
    instances: &mut Vec<SceneInstance>,
    seen_names: &mut BTreeSet<String>,
    mut inst: SceneInstance,
) -> Result<()> {
    if seen_names.contains(&inst.name) {
        let mut suffix = instances.len();
        loop {
            let candidate = format!("{}_{suffix}", inst.layer);
            if !seen_names.contains(&candidate) {
                inst.name = candidate;
                break;
            }
            suffix += 1;
        }
    }
    if instances.len() >= MAX_SCENE_INSTANCES {
        return Err(
            format!("build_scene exceeded maximum {MAX_SCENE_INSTANCES} total instances").into(),
        );
    }
    seen_names.insert(inst.name.clone());
    instances.push(inst);
    Ok(())
}

pub(super) fn call_scene_tool(
    session: &mut Session,
    name: &str,
    args: &Map<String, Value>,
) -> Result<ToolSuccess> {
    if name != "build_scene" {
        return Err(format!("unknown scene tool {name:?}").into());
    }

    let root_name_arg = optional_str(args, "name")?;
    let scene_name_arg = optional_str(args, "scene_name")?;
    if let Some(n) = root_name_arg {
        validate_scene_name(n, "scene name")?;
    }
    if let Some(sn) = scene_name_arg {
        validate_scene_name(sn, "scene_name")?;
    }
    let scene_name = root_name_arg.or(scene_name_arg).unwrap_or("scene");
    let pack_scene_name = scene_name_arg.unwrap_or(scene_name);

    let (assets, prototype_extras) = parse_scene_assets(session, args)?;

    let terrain_asset = optional_str(args, "terrain_asset")?;
    if let Some(t_name) = terrain_asset
        && !assets.contains_key(t_name)
    {
        return Err(
            format!("build_scene 'terrain_asset' references unknown asset {t_name:?}").into(),
        );
    }

    let explicit_placements = parse_scene_placements(args, &assets, terrain_asset)?;

    let mut instances = Vec::new();
    let mut seen_names = BTreeSet::new();

    if let Some(t_name) = terrain_asset
        && !explicit_placements.iter().any(|p| p.asset == t_name)
    {
        let auto_name = if explicit_placements.iter().any(|p| p.name == "terrain") {
            format!("{t_name}_terrain")
        } else {
            "terrain".to_owned()
        };
        push_unique_instance(
            &mut instances,
            &mut seen_names,
            SceneInstance {
                name: auto_name,
                asset: t_name.to_owned(),
                layer: "terrain".to_owned(),
                translation: [0.0, 0.0, 0.0],
                rotation_quat: quat_from_euler_deg([0.0, 0.0, 0.0]),
                scale: [1.0, 1.0, 1.0],
            },
        )?;
    }

    let mut exclusion_zones = parse_exclusion_zones(args)?;
    let auto_exclude_radius = optional_f64(args, "auto_exclude_placed_radius")?.unwrap_or(0.0);
    if auto_exclude_radius < 0.0 {
        return Err("build_scene 'auto_exclude_placed_radius' must be >= 0.0".into());
    }
    let auto_radius_f32 = auto_exclude_radius as f32;
    if !auto_radius_f32.is_finite() {
        return Err("build_scene 'auto_exclude_placed_radius' exceeds finite f32 range".into());
    }

    for inst in explicit_placements {
        if auto_radius_f32 > 0.0 && terrain_asset != Some(inst.asset.as_str()) {
            exclusion_zones.push(ExclusionZone::Circle {
                center: [inst.translation[0], inst.translation[1]],
                radius: auto_radius_f32,
            });
        }
        push_unique_instance(&mut instances, &mut seen_names, inst)?;
    }

    if let Some(scatters_val) = args.get("scatters").filter(|v| !v.is_null()) {
        let scatters_arr = scatters_val
            .as_array()
            .ok_or("build_scene 'scatters' must be an array of scatter objects")?;
        if scatters_arr.len() > MAX_SCATTER_LAYERS {
            return Err(format!(
                "build_scene 'scatters' supports at most {MAX_SCATTER_LAYERS} layers (got {})",
                scatters_arr.len()
            )
            .into());
        }
        if !scatters_arr.is_empty() {
            let terrain_name =
                terrain_asset.ok_or("build_scene 'scatters' requires 'terrain_asset' to be set")?;
            let terrain_mesh = &assets[terrain_name].mesh;
            for (idx, item) in scatters_arr.iter().enumerate() {
                let obj = item
                    .as_object()
                    .ok_or_else(|| format!("build_scene scatters[{idx}] must be an object"))?;
                let layer = require_str(obj, "layer")?;
                validate_scene_name(layer, "scatter layer")?;
                let asset = require_str(obj, "asset")?;
                if !assets.contains_key(asset) {
                    return Err(format!(
                        "build_scene scatters[{idx}] references unknown asset {asset:?}"
                    )
                    .into());
                }
                let opts = parse_scatter_options(obj, exclusion_zones.clone())?;
                let scattered = scatter_on_surface(terrain_mesh, asset, layer, &opts)?;
                for inst in scattered {
                    push_unique_instance(&mut instances, &mut seen_names, inst)?;
                }
            }
        }
    }

    let graph = SceneGraph {
        name: scene_name.to_owned(),
        assets,
        instances,
    };

    let (bmin, bmax) = if graph.instances.is_empty() {
        ([0.0; 3], [0.0; 3])
    } else {
        scene_bounds(&graph)?
    };
    let bsize = [bmax[0] - bmin[0], bmax[1] - bmin[1], bmax[2] - bmin[2]];

    let mut layers: BTreeMap<String, usize> = BTreeMap::new();
    for inst in &graph.instances {
        *layers.entry(inst.layer.clone()).or_insert(0) += 1;
    }

    let instances_preview: Vec<Value> = graph
        .instances
        .iter()
        .take(INSTANCES_PREVIEW_LIMIT)
        .map(|inst| {
            json!({
                "name": inst.name,
                "asset": inst.asset,
                "layer": inst.layer,
                "translation": inst.translation,
                "rotation_quat": inst.rotation_quat,
                "scale": inst.scale,
            })
        })
        .collect();

    let mut response = json!({
        "status": "ok",
        "name": graph.name,
        "prototype_count": graph.assets.len(),
        "instance_count": graph.instances.len(),
        "bounds": {
            "min": bmin,
            "max": bmax,
            "size": bsize,
        },
        "layers": layers,
        "instances_preview": instances_preview,
    });

    let bake_navmesh_flag = optional_bool(args, "bake_navmesh", false)?;
    let bake_trimesh_bvh_flag = optional_bool(args, "bake_trimesh_bvh", false)?;
    let bake_chunk_hlod_flag = optional_bool(args, "bake_chunk_hlod", false)?;
    let navmesh_cell_size = optional_f64(args, "navmesh_cell_size")?.unwrap_or(0.5) as f32;
    if !navmesh_cell_size.is_finite() || navmesh_cell_size <= 0.0 {
        return Err("build_scene 'navmesh_cell_size' must be finite and positive".into());
    }
    let hlod_target_triangles =
        optional_u32(args, "hlod_target_triangles")?.unwrap_or(256) as usize;
    if hlod_target_triangles < 4 {
        return Err("build_scene 'hlod_target_triangles' must be >= 4".into());
    }

    let mut world_physics_nav = WorldPhysicsNav::default();
    let mut world_compiler_json = Map::new();
    if (bake_navmesh_flag || bake_trimesh_bvh_flag || bake_chunk_hlod_flag)
        && !graph.instances.is_empty()
    {
        let merged_world_mesh = merge_scene_instances_to_polymesh(&graph);
        if bake_trimesh_bvh_flag {
            let bvh = bake_trimesh_bvh(&merged_world_mesh)?;
            world_compiler_json.insert(
                "trimesh_bvh".into(),
                json!({
                    "triangles": bvh.indices.len(),
                    "vertices": bvh.positions.len(),
                    "nodes": bvh.nodes.len(),
                }),
            );
            world_physics_nav
                .trimesh_bvhs
                .insert(pack_scene_name.to_owned(), bvh);
        }
        if bake_navmesh_flag {
            let nav_opts = NavMeshBakeOptions {
                cell_size: navmesh_cell_size,
                ..NavMeshBakeOptions::default()
            };
            let nav = bake_navmesh(&merged_world_mesh, &nav_opts)?;
            world_compiler_json.insert(
                "navmesh".into(),
                json!({
                    "polygons": nav.polys.len(),
                    "vertices": nav.vertices.len(),
                    "portals": nav.portals.len(),
                    "cell_size": navmesh_cell_size,
                }),
            );
            world_physics_nav
                .navmeshes
                .insert(pack_scene_name.to_owned(), nav);
        }
        if bake_chunk_hlod_flag {
            let hlod_pairs: Vec<(&PolyMesh, mold_runtime::Frame)> = graph
                .instances
                .iter()
                .filter_map(|inst| {
                    let asset = graph.assets.get(&inst.asset)?;
                    Some((
                        &asset.mesh,
                        mold_runtime::Frame {
                            translation: inst.translation,
                            rotation: quat_to_rotation_mat3(inst.rotation_quat),
                        },
                    ))
                })
                .collect();
            if !hlod_pairs.is_empty() {
                let hlod_mesh = bake_chunk_hlod(
                    &hlod_pairs,
                    &HlodOptions {
                        target_triangles: hlod_target_triangles,
                        ..HlodOptions::default()
                    },
                )?;
                let hlod_tris = mesh_model::triangulate(&hlod_mesh)
                    .map(|t| t.mesh.triangles.len())
                    .unwrap_or(hlod_mesh.faces.len());
                world_compiler_json.insert(
                    "chunk_hlod".into(),
                    json!({
                        "vertices": hlod_mesh.vertices.len(),
                        "faces": hlod_mesh.faces.len(),
                        "triangles": hlod_tris,
                        "target_triangles": hlod_target_triangles,
                    }),
                );
            }
        }
    }
    if !world_compiler_json.is_empty() {
        response["world_compiler"] = Value::Object(world_compiler_json);
    }

    if let Some(glb_path) = optional_str(args, "export_glb_path")? {
        let glb_path = glb_path.trim();
        if glb_path.is_empty() {
            return Err("build_scene 'export_glb_path' must be non-empty".into());
        }
        let bytes = export_scene_glb(&graph)?;
        let summary = verify_scene_glb(&bytes)?;
        super::super::tools::write_bytes_atomic(Path::new(glb_path), &bytes)?;
        response["export"] = json!({
            "path": glb_path,
            "format": "glb",
            "instanced": true,
            "byte_length": bytes.len(),
            "mesh_count": summary.mesh_count,
            "node_count": summary.node_count,
            "instance_node_count": summary.instance_node_count,
            "material_count": summary.material_count,
        });
    }

    if let Some(moldpack_path) = optional_str(args, "export_moldpack_path")? {
        let moldpack_path = moldpack_path.trim();
        if moldpack_path.is_empty() {
            return Err("build_scene 'export_moldpack_path' must be non-empty".into());
        }
        let referenced: BTreeSet<&str> = graph.instances.iter().map(|i| i.asset.as_str()).collect();
        let default_extras = ScenePrototypeExtras::default();
        let mut pack_assets: Vec<PackAsset> = Vec::new();
        for (asset_name, scene_asset) in &graph.assets {
            if !referenced.is_empty() && !referenced.contains(asset_name.as_str()) {
                continue;
            }
            let extras = prototype_extras.get(asset_name).unwrap_or(&default_extras);
            let packed = pack_asset_from_mesh(
                asset_name,
                &scene_asset.mesh,
                &extras.lods,
                &extras.colliders,
                &scene_asset.materials,
                &extras.embedded_textures,
                extras.skin.as_ref(),
            )?;
            pack_assets.push(packed);
        }
        let total_embedded_textures: usize = pack_assets.iter().map(|a| a.textures.len()).sum();
        let pack_instances: Vec<PackSceneInstance> = graph
            .instances
            .iter()
            .map(|inst| PackSceneInstance {
                name: inst.name.clone(),
                prototype: inst.asset.clone(),
                layer: inst.layer.clone(),
                translation: inst.translation,
                rotation_quat: inst.rotation_quat,
                scale: inst.scale,
                matrix: quat_to_matrix_col_major(inst.translation, inst.rotation_quat, inst.scale),
            })
            .collect();
        let pack_scene = PackScene {
            name: pack_scene_name.to_owned(),
            bounds: (bmin, bmax),
            instances: pack_instances,
        };
        let pack = MoldPack {
            assets: pack_assets,
            scenes: vec![pack_scene],
        };
        let has_world_data =
            !world_physics_nav.trimesh_bvhs.is_empty() || !world_physics_nav.navmeshes.is_empty();
        let bytes = if has_world_data {
            pack.to_bytes_with_world_data(&world_physics_nav)?
        } else {
            pack.to_bytes()?
        };
        let hdr = MoldPack::inspect_header(&bytes)?;
        super::super::tools::write_bytes_atomic(Path::new(moldpack_path), &bytes)?;
        let indexed = (hdr.flags & MOLDPAK_FLAG_INDEXED) != 0;
        let has_world_physics_nav = (hdr.flags & MOLDPAK_FLAG_WORLD_PHYSICS_NAV) != 0;
        response["moldpack"] = json!({
            "path": moldpack_path,
            "format": "moldpack",
            "magic": "MOLDPAK1",
            "version": hdr.version,
            "indexed": indexed,
            "has_world_physics_nav": has_world_physics_nav,
            "flags": hdr.flags,
            "bytes": bytes.len(),
            "content_hash": format!("{:016x}", hdr.content_hash),
            "asset_count": hdr.asset_count,
            "scene_count": hdr.scene_count,
            "instance_count": graph.instances.len(),
            "embedded_textures": total_embedded_textures,
        });
    }

    let cached_prototypes: BTreeMap<String, super::super::tools::CachedScenePrototype> = graph
        .assets
        .into_iter()
        .map(|(asset_name, scene_asset)| {
            let embedded_textures = prototype_extras
                .get(&asset_name)
                .map(|e| e.embedded_textures.clone())
                .unwrap_or_default();
            (
                asset_name,
                super::super::tools::CachedScenePrototype {
                    mesh: scene_asset.mesh,
                    materials: scene_asset.materials,
                    embedded_textures,
                },
            )
        })
        .collect();
    super::super::tools::store_session_scene(
        session,
        super::super::tools::CachedScene {
            prototypes: cached_prototypes,
            instances: graph.instances,
        },
    );

    Ok(ToolSuccess::Json(response))
}
