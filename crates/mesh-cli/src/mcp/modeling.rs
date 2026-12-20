//! High-level LLM-native flat modeling verbs compiled into atomic kernel transactions.
use crate::{
    Result, Session,
    mcp::tools::{
        ToolSuccess, optional_bool, optional_f32, optional_str, optional_u32, optional_u64,
        parse_vec3_f64, require_f32, require_str, tool_def,
    },
    protocol::{Request, ResponseDetail},
};
use mesh_document::{
    Command as DocumentCommand, Content, EntityKind, EntityRef, SelectionOperation,
    program::{Source, Target},
    targets,
};
use mesh_model::{
    BevelAttributePolicy, BooleanKind, EdgeId, FaceId, Operation, PolyMesh, Primitive,
    RegionAttributePolicy, VertexId,
};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet, HashMap};

#[path = "modeling_assembly.rs"]
mod assembly_verb;
#[path = "modeling_cad.rs"]
mod cad;
#[path = "modeling_character.rs"]
mod character_verb;
#[path = "modeling_game.rs"]
mod game;
#[path = "modeling_import.rs"]
mod import_verbs;
#[path = "modeling_rig.rs"]
mod rig_verb;
#[path = "modeling_scene.rs"]
mod scene_verb;
#[path = "modeling_sculpt.rs"]
mod sculpt;
#[path = "modeling_synth.rs"]
mod synth_verb;
#[path = "modeling_world.rs"]
mod world;

const SHARP_EDGE_MAX_DOT: f64 = 0.999;
const IDENTITY_F32: [[f32; 3]; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
const MAX_BATCHED_BOOLEAN_TOOLS: usize = 32;
const MAX_BOOLEAN_CHUNK_TRIANGLES: usize = 512;
const MAX_TRIANGULATE_FACES_BATCH: usize = 256;

pub(crate) struct CompiledVerb {
    pub(crate) commands: Vec<DocumentCommand>,
    pub(crate) extra_metadata: Map<String, Value>,
}

pub(crate) fn is_modeling_tool(name: &str) -> bool {
    assembly_verb::is_assembly_tool(name)
        || cad::is_cad_tool(name)
        || character_verb::is_character_tool(name)
        || game::is_game_tool(name)
        || import_verbs::is_import_tool(name)
        || rig_verb::is_rig_tool(name)
        || scene_verb::is_scene_tool(name)
        || sculpt::is_sculpt_tool(name)
        || synth_verb::is_synth_tool(name)
        || world::is_world_tool(name)
        || matches!(
            name,
            "select_geometry"
                | "extrude_faces"
                | "inset_faces"
                | "bevel_edges"
                | "boolean_op"
                | "sketch_extrude"
                | "transform_or_pattern"
                | "subdivide_or_smooth"
        )
}

pub(crate) fn definitions() -> Vec<Value> {
    let mut defs = vec![
        tool_def(
            "select_geometry",
            "Select faces aligned with a normal direction into a named selection and immediately return matched_count, entity_kind, revision, and document_id.",
            json!({
                "type": "object",
                "properties": {
                    "name": { "type": "string", "description": "Selection name (e.g. 'top'); later referenced as '$top' or 'top'." },
                    "normal": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3, "description": "Target unit normal vector [x, y, z]." },
                    "min_dot": { "type": "number", "minimum": -1.0, "maximum": 1.0, "default": 0.99, "description": "Minimum dot product with normal (default 0.99)." },
                    "expected_revision": { "type": "integer", "minimum": 0 },
                    "request_id": { "type": "string" }
                },
                "required": ["name", "normal"],
                "additionalProperties": false
            }),
            false,
        ),
        tool_def(
            "extrude_faces",
            "Extrude a named face selection (auto-prefixing '$') or explicit face IDs by an explicit 3D offset or along the selection's average outward normal by distance.",
            json!({
                "type": "object",
                "properties": {
                    "target": { "type": "string", "description": "Selection or output role name (e.g. '$top' or 'top'). Mutually exclusive with 'faces'." },
                    "faces": { "type": "array", "items": { "type": "integer", "minimum": 1 }, "minItems": 1, "description": "Explicit face IDs to extrude. Mutually exclusive with 'target'." },
                    "offset": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3, "description": "Explicit 3D extrusion vector [dx, dy, dz]." },
                    "distance": { "type": "number", "description": "Signed extrusion distance along the target faces' average unit normal (positive = outward, negative = inward)." },
                    "output_prefix": { "type": "string" },
                    "prepare_only": { "type": "boolean", "default": false },
                    "expected_revision": { "type": "integer", "minimum": 0 },
                    "request_id": { "type": "string" }
                },
                "additionalProperties": false
            }),
            false,
        ),
        tool_def(
            "inset_faces",
            "Inset a planar face or face region by distance, optionally chaining a boss (+depth) or pocket (-depth) extrusion in one atomic transaction.",
            json!({
                "type": "object",
                "properties": {
                    "target": { "type": "string", "description": "Selection or output role name (e.g. '$top' or 'top'). Mutually exclusive with 'faces'." },
                    "faces": { "type": "array", "items": { "type": "integer", "minimum": 1 }, "minItems": 1, "description": "Explicit face IDs to inset. Mutually exclusive with 'target'." },
                    "distance": { "type": "number", "exclusiveMinimum": 0.0, "description": "Positive inward inset distance." },
                    "depth": { "type": "number", "description": "Optional extrusion depth chained onto the inset face along its normal (+boss / -pocket) in the same atomic transaction." },
                    "output_prefix": { "type": "string" },
                    "prepare_only": { "type": "boolean", "default": false },
                    "expected_revision": { "type": "integer", "minimum": 0 },
                    "request_id": { "type": "string" }
                },
                "required": ["distance"],
                "additionalProperties": false
            }),
            false,
        ),
        tool_def(
            "bevel_edges",
            "Chamfer (segments=1) or round-bevel (segments>1) sharp edges from a named edge/face selection or all sharp edges of the current mesh. Automatically falls back to exact planar-cap chamfers on rounded-rectangle, circular, and tessellated-arc perimeters.",
            json!({
                "type": "object",
                "properties": {
                    "target": { "type": "string", "description": "Edge or face selection/output name (e.g. '$top', '$body.edges.top_outer', '$body.faces'), or 'all' (default: all sharp edges of the mesh)." },
                    "width": { "type": "number", "exclusiveMinimum": 0.0, "description": "Positive bevel width." },
                    "segments": { "type": "integer", "minimum": 1, "maximum": 16, "default": 1, "description": "1 = flat chamfer (connected_bevel or planar_cap_chamfer); 2..=16 = rounded_bevel." },
                    "output_prefix": { "type": "string" },
                    "prepare_only": { "type": "boolean", "default": false },
                    "expected_revision": { "type": "integer", "minimum": 0 },
                    "request_id": { "type": "string" }
                },
                "required": ["width"],
                "additionalProperties": false
            }),
            false,
        ),
        tool_def(
            "boolean_op",
            "Run an atomic exact solid Boolean (union, difference, or intersection) against one primitive 'tool' or a batched 'tools' array (1..=32 primitives). Automatically triangulates declared quad surfaces (from loft_sections/revolve_profile/sweep_profile) in the same transaction; disjoint tools merge into one single-pass or bounded chunked BooleanSolid, while overlapping tools fall back to sequential atomic passes.",
            json!({
                "type": "object",
                "properties": {
                    "operation": { "type": "string", "enum": ["union", "difference", "intersection"] },
                    "tool": {
                        "type": "object",
                        "description": "Single primitive tool (mutually exclusive with 'tools').",
                        "properties": {
                            "kind": { "type": "string", "enum": ["box", "cylinder", "sphere", "cone"] },
                            "size": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3, "description": "[x, y, z] dimensions for box." },
                            "radius": { "type": "number", "exclusiveMinimum": 0.0, "description": "Radius for cylinder, sphere, or cone." },
                            "height": { "type": "number", "exclusiveMinimum": 0.0, "description": "Height for cylinder or cone." },
                            "segments": { "type": "integer", "minimum": 3, "maximum": 64 },
                            "rings": { "type": "integer", "minimum": 2, "maximum": 63, "description": "Latitude rings for sphere." },
                            "center": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3, "description": "World-space translation [x, y, z] applied after rotation." },
                            "rotation_deg": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3, "description": "XYZ Euler rotation in degrees [rx, ry, rz]." }
                        },
                        "required": ["kind"],
                        "additionalProperties": false
                    },
                    "tools": {
                        "type": "array",
                        "minItems": 1,
                        "maxItems": 32,
                        "description": "Batched array of 1..=32 primitive tools (mutually exclusive with 'tool').",
                        "items": {
                            "type": "object",
                            "properties": {
                                "kind": { "type": "string", "enum": ["box", "cylinder", "sphere", "cone"] },
                                "size": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3, "description": "[x, y, z] dimensions for box." },
                                "radius": { "type": "number", "exclusiveMinimum": 0.0, "description": "Radius for cylinder, sphere, or cone." },
                                "height": { "type": "number", "exclusiveMinimum": 0.0, "description": "Height for cylinder or cone." },
                                "segments": { "type": "integer", "minimum": 3, "maximum": 64 },
                                "rings": { "type": "integer", "minimum": 2, "maximum": 63, "description": "Latitude rings for sphere." },
                                "center": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3, "description": "World-space translation [x, y, z] applied after rotation." },
                                "rotation_deg": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3, "description": "XYZ Euler rotation in degrees [rx, ry, rz]." }
                            },
                            "required": ["kind"],
                            "additionalProperties": false
                        }
                    },
                    "output_prefix": { "type": "string" },
                    "prepare_only": { "type": "boolean", "default": false },
                    "expected_revision": { "type": "integer", "minimum": 0 },
                    "request_id": { "type": "string" }
                },
                "required": ["operation"],
                "additionalProperties": false
            }),
            false,
        ),
        tool_def(
            "sketch_extrude",
            "Build a 2D planar profile (rectangle, circle, rounded_rectangle, or polygon) with optional named holes and extrude it into a watertight 3D solid in one atomic transaction.",
            json!({
                "type": "object",
                "properties": {
                    "outer": {
                        "type": "object",
                        "description": "Outer 2D contour: { kind: 'rectangle'|'circle'|'rounded_rectangle'|'polygon', ... }.",
                        "properties": {
                            "kind": { "type": "string", "enum": ["rectangle", "circle", "rounded_rectangle", "polygon", "slot", "regular_polygon"] },
                            "center": { "type": "array", "items": { "type": "number" }, "minItems": 2, "maxItems": 2 },
                            "size": { "type": "array", "items": { "type": "number" }, "minItems": 2, "maxItems": 2 },
                            "width": { "type": "number" },
                            "height": { "type": "number" },
                            "length": { "type": "number" },
                            "radius": { "type": "number" },
                            "segments": { "type": "integer", "minimum": 1, "maximum": 64 },
                            "sides": { "type": "integer", "minimum": 3, "maximum": 64 },
                            "rotation_degrees": { "type": "number" },
                            "points": { "type": "array", "items": { "type": "array", "items": { "type": "number" }, "minItems": 2, "maxItems": 2 }, "minItems": 3 }
                        },
                        "required": ["kind"],
                        "additionalProperties": false
                    },
                    "holes": {
                        "type": "array",
                        "description": "Optional named 2D hole contours inside outer.",
                        "items": {
                            "type": "object",
                            "properties": {
                                "name": { "type": "string" },
                                "kind": { "type": "string", "enum": ["rectangle", "circle", "rounded_rectangle", "polygon", "slot", "regular_polygon"] },
                                "shape": { "type": "object", "description": "Optional nested ProfileShape object instead of flat kind/params." },
                                "center": { "type": "array", "items": { "type": "number" }, "minItems": 2, "maxItems": 2 },
                                "size": { "type": "array", "items": { "type": "number" }, "minItems": 2, "maxItems": 2 },
                                "width": { "type": "number" },
                                "height": { "type": "number" },
                                "length": { "type": "number" },
                                "radius": { "type": "number" },
                                "segments": { "type": "integer", "minimum": 1, "maximum": 64 },
                                "sides": { "type": "integer", "minimum": 3, "maximum": 64 },
                                "rotation_degrees": { "type": "number" },
                                "points": { "type": "array", "items": { "type": "array", "items": { "type": "number" }, "minItems": 2, "maxItems": 2 }, "minItems": 3 }
                            },
                            "required": ["name"],
                            "additionalProperties": false
                        }
                    },
                    "height": { "type": "number", "exclusiveMinimum": 0.0, "description": "Positive extrusion height along plane_normal." },
                    "plane_origin": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3, "default": [0.0, 0.0, 0.0] },
                    "plane_normal": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3, "default": [0.0, 0.0, 1.0] },
                    "output_prefix": { "type": "string" },
                    "prepare_only": { "type": "boolean", "default": false },
                    "expected_revision": { "type": "integer", "minimum": 0 },
                    "request_id": { "type": "string" }
                },
                "required": ["outer", "height"],
                "additionalProperties": false
            }),
            false,
        ),
        tool_def(
            "transform_or_pattern",
            "Translate, rotate, scale, mirror, mirror_weld (symmetry mirror with automatic center-seam welding and interior cap removal), or pattern (linear_array, radial_array) the entire mesh or a named selection in one atomic transaction.",
            json!({
                "type": "object",
                "properties": {
                    "mode": { "type": "string", "enum": ["translate", "rotate", "scale", "mirror", "mirror_weld", "linear_array", "radial_array"] },
                    "target": { "type": "string", "description": "Optional selection/output name (auto-prefixed with '$') or 'all' (default: all vertices/faces of the mesh)." },
                    "offset": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3, "description": "Translation vector for translate (or spacing alias for linear_array)." },
                    "axis": {
                        "description": "Rotation or radial_array axis direction [x, y, z] (default [0, 0, 1]), or cardinal symmetry plane axis ('x', 'y', 'z', or unit vector; default 'x') for mode='mirror_weld'.",
                        "oneOf": [
                            { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3 },
                            { "type": "string", "enum": ["x", "y", "z"] }
                        ]
                    },
                    "origin": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3, "description": "Pivot or plane origin (default [0, 0, 0])." },
                    "angle_deg": { "type": "number", "description": "Rotation angle in degrees for rotate, or step angle for radial_array (default 360 / count)." },
                    "scale": {
                        "description": "Uniform positive scale number or [sx, sy, sz] array for mode='scale'.",
                        "oneOf": [
                            { "type": "number", "exclusiveMinimum": 0.0 },
                            { "type": "array", "items": { "type": "number", "exclusiveMinimum": 0.0 }, "minItems": 3, "maxItems": 3 }
                        ]
                    },
                    "plane_normal": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3, "description": "Mirror plane normal for mode='mirror'." },
                    "keep_original": { "type": "boolean", "default": true, "description": "Whether mode='mirror' keeps the original component." },
                    "keep_positive": { "type": "boolean", "default": true, "description": "Retain positive half-space when source straddles the symmetry plane for mode='mirror_weld' (default true)." },
                    "clip_center": { "type": "boolean", "default": true, "description": "Clip faces straddling the symmetry plane at axis == 0 for mode='mirror_weld' (default true)." },
                    "weld_tolerance": { "type": "number", "minimum": 0.0, "default": 0.001, "description": "Symmetry-plane snap and weld tolerance for mode='mirror_weld' (default 1e-3)." },
                    "offset_mirrored_uv": { "type": "boolean", "default": false, "description": "Offset mirrored UVs by +0.5 in U for unique texture painting for mode='mirror_weld' (default false)." },
                    "count": { "type": "integer", "minimum": 1, "maximum": 16, "description": "Total instance count (including original) for linear_array or radial_array." },
                    "spacing": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3, "description": "Per-instance offset vector for mode='linear_array'." },
                    "output_prefix": { "type": "string" },
                    "prepare_only": { "type": "boolean", "default": false },
                    "expected_revision": { "type": "integer", "minimum": 0 },
                    "request_id": { "type": "string" }
                },
                "required": ["mode"],
                "additionalProperties": false
            }),
            false,
        ),
        tool_def(
            "subdivide_or_smooth",
            "Run 1..=4 chained Catmull-Clark subdivision passes over all faces or a named component selection in one atomic transaction.",
            json!({
                "type": "object",
                "properties": {
                    "levels": { "type": "integer", "minimum": 1, "maximum": 4, "default": 1, "description": "Number of Catmull-Clark subdivision passes (1..=4)." },
                    "target": { "type": "string", "description": "Optional face selection/output name (auto-prefixed with '$') or 'all' (default: all faces)." },
                    "output_prefix": { "type": "string" },
                    "prepare_only": { "type": "boolean", "default": false },
                    "expected_revision": { "type": "integer", "minimum": 0 },
                    "request_id": { "type": "string" }
                },
                "additionalProperties": false
            }),
            false,
        ),
    ];
    defs.extend(assembly_verb::definitions());
    defs.extend(cad::definitions());
    defs.extend(game::definitions());
    defs.extend(import_verbs::definitions());
    defs.extend(character_verb::definitions());
    defs.extend(rig_verb::definitions());
    defs.extend(scene_verb::definitions());
    defs.extend(sculpt::definitions());
    defs.extend(synth_verb::definitions());
    defs.extend(world::definitions());
    defs
}

fn ensure_dollar(name: &str) -> Result<String> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err("target selection name must be non-empty".into());
    }
    if trimmed.starts_with('$') {
        Ok(trimmed.to_owned())
    } else {
        Ok(format!("${trimmed}"))
    }
}

fn strip_dollar(name: &str) -> &str {
    name.trim().strip_prefix('$').unwrap_or(name.trim())
}

fn optional_f64(obj: &Map<String, Value>, key: &str) -> Result<Option<f64>> {
    match obj.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => {
            let n = v
                .as_f64()
                .ok_or_else(|| format!("field {key:?} must be a number"))?;
            if !n.is_finite() {
                return Err(format!("field {key:?} must be finite").into());
            }
            Ok(Some(n))
        }
    }
}

fn require_f64(obj: &Map<String, Value>, key: &str) -> Result<f64> {
    optional_f64(obj, key)?.ok_or_else(|| format!("missing required numeric field {key:?}").into())
}

fn optional_vec3_f64(obj: &Map<String, Value>, key: &str) -> Result<Option<[f64; 3]>> {
    match obj.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => {
            let arr: [f64; 3] = serde_json::from_value(v.clone())
                .map_err(|e| format!("field {key:?} must be a [x, y, z] numeric array: {e}"))?;
            if arr.iter().any(|x| !x.is_finite()) {
                return Err(format!("field {key:?} must contain finite numbers").into());
            }
            Ok(Some(arr))
        }
    }
}

fn optional_vec2_f32(obj: &Map<String, Value>, key: &str) -> Result<Option<[f32; 2]>> {
    match obj.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => {
            let arr: [f64; 2] = serde_json::from_value(v.clone())
                .map_err(|e| format!("field {key:?} must be a [x, y] numeric array: {e}"))?;
            if arr.iter().any(|x| !x.is_finite()) {
                return Err(format!("field {key:?} must contain finite numbers").into());
            }
            Ok(Some([arr[0] as f32, arr[1] as f32]))
        }
    }
}

fn to_f32_vec3(v: [f64; 3], label: &str) -> Result<[f32; 3]> {
    let out = [v[0] as f32, v[1] as f32, v[2] as f32];
    if out.iter().any(|x| !x.is_finite()) {
        return Err(format!("{label} exceeds finite f32 range").into());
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
        return Err("transform matrix exceeds finite f32 range".into());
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

fn mat_mul_vec3(m: &[[f64; 3]; 3], v: [f64; 3]) -> [f64; 3] {
    [
        m[0][0] * v[0] + m[0][1] * v[1] + m[0][2] * v[2],
        m[1][0] * v[0] + m[1][1] * v[1] + m[1][2] * v[2],
        m[2][0] * v[0] + m[2][1] * v[1] + m[2][2] * v[2],
    ]
}

fn normalize_f64(v: [f64; 3], label: &str) -> Result<[f64; 3]> {
    if v.iter().any(|x| !x.is_finite()) {
        return Err(format!("{label} must contain finite coordinates").into());
    }
    let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if !len.is_finite() || len <= 1e-12 {
        return Err(format!("{label} must be nonzero").into());
    }
    Ok([v[0] / len, v[1] / len, v[2] / len])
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

fn axis_angle_matrix_f64(axis: [f64; 3], angle_deg: f64) -> Result<[[f64; 3]; 3]> {
    let a = normalize_f64(axis, "rotation axis")?;
    let (s, c) = sin_cos_degrees(angle_deg);
    let t = 1.0 - c;
    let [x, y, z] = a;
    Ok([
        [t * x * x + c, t * x * y - s * z, t * x * z + s * y],
        [t * x * y + s * z, t * y * y + c, t * y * z - s * x],
        [t * x * z - s * y, t * y * z + s * x, t * z * z + c],
    ])
}

fn z_to_normal_matrix_f64(normal: [f64; 3]) -> Result<[[f64; 3]; 3]> {
    let n = normalize_f64(normal, "plane_normal")?;
    if n[2] > 1.0 - 1e-12 {
        return Ok([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]);
    }
    if n[2] < -1.0 + 1e-12 {
        return Ok([[1.0, 0.0, 0.0], [0.0, -1.0, 0.0], [0.0, 0.0, -1.0]]);
    }
    // Rotate [0, 0, 1] -> n around axis = [0, 0, 1] x n = [-n.y, n.x, 0].
    let sin_a = n[0].hypot(n[1]);
    let cos_a = n[2];
    let kx = -n[1] / sin_a;
    let ky = n[0] / sin_a;
    let t = 1.0 - cos_a;
    Ok([
        [t * kx * kx + cos_a, t * kx * ky, sin_a * ky],
        [t * kx * ky, t * ky * ky + cos_a, -sin_a * kx],
        [-sin_a * ky, sin_a * kx, cos_a],
    ])
}

fn face_outer_ring(face: &mesh_model::PolyFace) -> &[VertexId] {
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
        .ok_or_else(|| format!("face {} not found in mesh", face_id.0))?;
    let outer = face_outer_ring(face);
    if outer.len() < 3 {
        return Err(format!("face {} has fewer than 3 outer vertices", face_id.0).into());
    }
    let mut n = [0.0f64; 3];
    for i in 0..outer.len() {
        let a = mesh
            .vertices
            .get(&outer[i])
            .ok_or_else(|| format!("vertex {} missing in mesh", outer[i].0))?;
        let b = mesh
            .vertices
            .get(&outer[(i + 1) % outer.len()])
            .ok_or_else(|| format!("vertex {} missing in mesh", outer[(i + 1) % outer.len()].0))?;
        let (ax, ay, az) = (f64::from(a[0]), f64::from(a[1]), f64::from(a[2]));
        let (bx, by, bz) = (f64::from(b[0]), f64::from(b[1]), f64::from(b[2]));
        n[0] += (ay - by) * (az + bz);
        n[1] += (az - bz) * (ax + bx);
        n[2] += (ax - bx) * (ay + by);
    }
    let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
    if !len.is_finite() || len <= 1e-12 {
        return Err("face normal must be nonzero".into());
    }
    Ok((0.5 * len, [n[0] / len, n[1] / len, n[2] / len]))
}

fn face_normal_f64(mesh: &PolyMesh, face_id: FaceId) -> Result<[f64; 3]> {
    Ok(face_area_and_normal_f64(mesh, face_id)?.1)
}

fn average_face_normal_f64(mesh: &PolyMesh, faces: &[FaceId]) -> Result<[f64; 3]> {
    if faces.is_empty() {
        return Err("cannot compute average normal of an empty face set".into());
    }
    let mut sum = [0.0f64; 3];
    for &fid in faces {
        let n = face_normal_f64(mesh, fid)?;
        sum[0] += n[0];
        sum[1] += n[1];
        sum[2] += n[2];
    }
    normalize_f64(sum, "average target face normal")
}

fn resolve_named_entities(content: &Content, name: &str) -> Result<Vec<EntityRef>> {
    let bare = strip_dollar(name);
    if bare.is_empty() {
        return Err("selection name must be non-empty".into());
    }
    if let (Some(sel), Some(out)) = (content.selections.get(bare), content.outputs.get(bare)) {
        if sel != out {
            return Err(format!("ambiguous selection/output name {bare:?}").into());
        }
        if sel.entities.is_empty() {
            return Err(format!("selection {bare:?} is empty").into());
        }
        return Ok(sel.entities.clone());
    }
    if let Some(sel) = content
        .selections
        .get(bare)
        .or_else(|| content.outputs.get(bare))
    {
        if sel.entities.is_empty() {
            return Err(format!("selection {bare:?} is empty").into());
        }
        return Ok(sel.entities.clone());
    }
    if content.components.contains_key(bare) {
        for kind in [EntityKind::Face, EntityKind::Edge, EntityKind::Vertex] {
            let target = Target {
                source: Source::Component {
                    name: bare.to_owned(),
                },
                entity_kind: kind,
                min_count: 1,
                max_count: 100_000,
            };
            if let Ok(sel) = targets::resolve(content, &target) {
                return Ok(sel.entities);
            }
        }
    }
    Err(format!("unknown selection or output {name:?}").into())
}

fn parse_face_ids_arg(args: &Map<String, Value>) -> Result<Option<Vec<FaceId>>> {
    match args.get("faces") {
        None | Some(Value::Null) => Ok(None),
        Some(v) => {
            let raw: Vec<u64> = serde_json::from_value(v.clone())
                .map_err(|e| format!("field \"faces\" must be an array of face IDs: {e}"))?;
            if raw.is_empty() {
                return Err("field \"faces\" must be non-empty".into());
            }
            Ok(Some(raw.into_iter().map(FaceId).collect()))
        }
    }
}

fn edge_key(pair: [VertexId; 2]) -> [VertexId; 2] {
    if pair[0] < pair[1] {
        pair
    } else {
        [pair[1], pair[0]]
    }
}

fn find_sharp_edges(
    mesh: &PolyMesh,
    restrict_faces: Option<&BTreeSet<FaceId>>,
) -> Result<Vec<EdgeId>> {
    let mut incidence: BTreeMap<[VertexId; 2], Vec<FaceId>> = BTreeMap::new();
    let mut normals: BTreeMap<FaceId, [f64; 3]> = BTreeMap::new();
    for (&fid, face) in &mesh.faces {
        normals.insert(fid, face_normal_f64(mesh, fid)?);
        for (i, j) in face.boundary_corner_pairs()? {
            incidence
                .entry(edge_key([face.vertices[i], face.vertices[j]]))
                .or_default()
                .push(fid);
        }
    }
    let mut sharp = Vec::new();
    for (&eid, edge) in &mesh.edges {
        let Some(adj) = incidence.get(&edge_key(edge.vertices)) else {
            continue;
        };
        if adj.len() != 2 {
            continue;
        }
        if let Some(allowed) = restrict_faces
            && !allowed.contains(&adj[0])
            && !allowed.contains(&adj[1])
        {
            continue;
        }
        let n0 = normals[&adj[0]];
        let n1 = normals[&adj[1]];
        let d = n0[0] * n1[0] + n0[1] * n1[1] + n0[2] * n1[2];
        if d < SHARP_EDGE_MAX_DOT {
            sharp.push(eid);
        }
    }
    Ok(sharp)
}

fn connected_edge_components(mesh: &PolyMesh, edges: &[EdgeId]) -> Vec<Vec<EdgeId>> {
    let mut remaining: BTreeSet<EdgeId> = edges.iter().copied().collect();
    let mut components = Vec::new();
    while let Some(&seed) = remaining.first() {
        remaining.remove(&seed);
        let mut comp = vec![seed];
        let mut verts: BTreeSet<VertexId> = mesh
            .edges
            .get(&seed)
            .map(|e| e.vertices.into_iter().collect())
            .unwrap_or_default();
        loop {
            let mut added = Vec::new();
            for &eid in &remaining {
                if let Some(e) = mesh.edges.get(&eid)
                    && e.vertices.iter().any(|v| verts.contains(v))
                {
                    added.push(eid);
                }
            }
            if added.is_empty() {
                break;
            }
            for eid in added {
                remaining.remove(&eid);
                if let Some(e) = mesh.edges.get(&eid) {
                    verts.extend(e.vertices);
                }
                comp.push(eid);
            }
        }
        comp.sort();
        components.push(comp);
    }
    components
}

fn parse_profile_shape(obj: &Map<String, Value>) -> Result<mesh_model::ProfileShape> {
    let kind = require_str(obj, "kind")?;
    match kind {
        "rectangle" => {
            let center = optional_vec2_f32(obj, "center")?.unwrap_or([0.0, 0.0]);
            let size = match optional_vec2_f32(obj, "size")? {
                Some(s) => s,
                None => [require_f32(obj, "width")?, require_f32(obj, "height")?],
            };
            Ok(mesh_model::ProfileShape::Rectangle { center, size })
        }
        "circle" => {
            let center = optional_vec2_f32(obj, "center")?.unwrap_or([0.0, 0.0]);
            let radius = require_f32(obj, "radius")?;
            let segments = optional_u32(obj, "segments")?.unwrap_or(24);
            Ok(mesh_model::ProfileShape::Circle {
                center,
                radius,
                segments,
            })
        }
        "rounded_rectangle" => {
            let center = optional_vec2_f32(obj, "center")?.unwrap_or([0.0, 0.0]);
            let size = match optional_vec2_f32(obj, "size")? {
                Some(s) => s,
                None => [require_f32(obj, "width")?, require_f32(obj, "height")?],
            };
            let radius = require_f32(obj, "radius")?;
            let segments = optional_u32(obj, "segments")?.unwrap_or(6);
            Ok(mesh_model::ProfileShape::RoundedRectangle {
                center,
                size,
                radius,
                segments,
            })
        }
        "polygon" => {
            let pts_val = obj
                .get("points")
                .ok_or("polygon profile shape requires 'points' array of [x, y] pairs")?;
            let pts: Vec<[f64; 2]> = serde_json::from_value(pts_val.clone())
                .map_err(|e| format!("polygon 'points' invalid: {e}"))?;
            if pts.len() < 3 {
                return Err("polygon profile shape requires at least 3 points".into());
            }
            let mut out = Vec::with_capacity(pts.len());
            for p in pts {
                if !p[0].is_finite() || !p[1].is_finite() {
                    return Err("polygon points must be finite".into());
                }
                out.push([p[0] as f32, p[1] as f32]);
            }
            Ok(mesh_model::ProfileShape::Polygon { points: out })
        }
        "slot" => {
            let center = optional_vec2_f32(obj, "center")?.unwrap_or([0.0, 0.0]);
            let length = require_f32(obj, "length")?;
            let width = require_f32(obj, "width")?;
            let segments = optional_u32(obj, "segments")?.unwrap_or(12);
            Ok(mesh_model::ProfileShape::Slot {
                center,
                length,
                width,
                segments,
            })
        }
        "regular_polygon" => {
            let center = optional_vec2_f32(obj, "center")?.unwrap_or([0.0, 0.0]);
            let radius = require_f32(obj, "radius")?;
            let sides = optional_u32(obj, "sides")?.unwrap_or(6);
            let rotation_degrees = optional_f32(obj, "rotation_degrees")?.unwrap_or(0.0);
            Ok(mesh_model::ProfileShape::RegularPolygon {
                center,
                radius,
                sides,
                rotation_degrees,
            })
        }
        other => Err(format!("unsupported profile shape kind {other:?}").into()),
    }
}

fn quantize_dyadic(v: f64, q: f64) -> f64 {
    (v / q).round() * q
}

/// Transform a rotated `Box`, `Cylinder`, or `Cone` onto an exact dyadic grid in `f32`
/// so every polygon face (all 6 box quads, cylinder side quads and n-gon caps, cone base cap)
/// remains 100% mathematically coplanar in exact `BigRational` BSP arithmetic with zero f32 twist.
fn apply_exact_planar_rotation(
    mesh: &mut PolyMesh,
    primitive: &Primitive,
    rot: &[[f64; 3]; 3],
    center: [f64; 3],
) -> Result<bool> {
    let (sx, sy, sz, is_radial) = match *primitive {
        Primitive::Box { size } => (
            f64::from(size[0]),
            f64::from(size[1]),
            f64::from(size[2]),
            false,
        ),
        Primitive::Cylinder { radius, height, .. } | Primitive::Cone { radius, height, .. } => (
            f64::from(radius),
            f64::from(radius),
            f64::from(height),
            true,
        ),
        _ => return Ok(false),
    };
    if sx <= 0.0 || sy <= 0.0 || sz <= 0.0 {
        return Ok(false);
    }

    let max_mag = center
        .iter()
        .map(|c| c.abs())
        .fold(sx.max(sy).max(sz).max(1.0), f64::max);
    let exp = max_mag.log2().ceil() as i32;
    // 11-bit basis vectors * 9-bit trig (1/512) + 2-bit sum headroom = 22 <= 24 f32 mantissa bits.
    let q = 2.0_f64.powi(exp - 11);

    let u = [rot[0][0], rot[1][0], rot[2][0]];
    let v = [rot[0][1], rot[1][1], rot[2][1]];
    let w = [rot[0][2], rot[1][2], rot[2][2]];

    let cq = center.map(|c| quantize_dyadic(c, q));
    let uq = u.map(|a| quantize_dyadic(sx * a, q));
    let vq = v.map(|a| quantize_dyadic(sy * a, q));
    let wq = w.map(|a| quantize_dyadic(sz * a, q));

    for pos in mesh.vertices.values_mut() {
        let p = [f64::from(pos[0]), f64::from(pos[1]), f64::from(pos[2])];
        let (fu, fv, fw) = if is_radial {
            let ck = ((p[0] / sx) * 512.0).round() / 512.0;
            let sk = ((p[1] / sy) * 512.0).round() / 512.0;
            let zk = ((p[2] / sz) * 2.0).round() * 0.5;
            (ck, sk, zk)
        } else {
            let fx = ((p[0] / sx) * 2.0).round() * 0.5;
            let fy = ((p[1] / sy) * 2.0).round() * 0.5;
            let fz = ((p[2] / sz) * 2.0).round() * 0.5;
            (fx, fy, fz)
        };
        let moved = [
            cq[0] + fu * uq[0] + fv * vq[0] + fw * wq[0],
            cq[1] + fu * uq[1] + fv * vq[1] + fw * wq[1],
            cq[2] + fu * uq[2] + fv * vq[2] + fw * wq[2],
        ];
        *pos = to_f32_vec3(moved, "boolean tool vertex")?;
    }
    Ok(true)
}

fn build_boolean_tool_mesh(tool: &Map<String, Value>) -> Result<PolyMesh> {
    let kind = require_str(tool, "kind")?;
    let primitive = match kind {
        "box" => {
            let size: [f32; 3] = match tool.get("size") {
                None | Some(Value::Null) => [1.0, 1.0, 1.0],
                Some(v) => serde_json::from_value(v.clone())
                    .map_err(|e| format!("tool.size invalid: {e}"))?,
            };
            Primitive::Box { size }
        }
        "cylinder" => Primitive::Cylinder {
            radius: require_f32(tool, "radius")?,
            height: require_f32(tool, "height")?,
            segments: optional_u32(tool, "segments")?.unwrap_or(24),
        },
        "sphere" => Primitive::Sphere {
            radius: require_f32(tool, "radius")?,
            segments: optional_u32(tool, "segments")?.unwrap_or(16),
            rings: optional_u32(tool, "rings")?.unwrap_or(10),
        },
        "cone" => Primitive::Cone {
            radius: require_f32(tool, "radius")?,
            height: require_f32(tool, "height")?,
            segments: optional_u32(tool, "segments")?.unwrap_or(24),
        },
        other => {
            return Err(format!(
                "unsupported boolean_op tool kind {other:?}; expected box, cylinder, sphere, or cone"
            )
            .into());
        }
    };

    let center = optional_vec3_f64(tool, "center")?.unwrap_or([0.0, 0.0, 0.0]);
    let rotation_deg = optional_vec3_f64(tool, "rotation_deg")?.unwrap_or([0.0, 0.0, 0.0]);

    let (_plan, mut mesh) = mesh_model::plan_and_evaluate(
        &PolyMesh::default(),
        &Operation::Primitive(primitive.clone()),
    )?;

    // Spheres are rotationally symmetric; skipping redundant Euler rotation preserves exact
    // planar latitude-band quads and avoids f32 diagonal twist in exact BSP.
    let has_rot =
        rotation_deg.iter().any(|&a| a != 0.0) && !matches!(primitive, Primitive::Sphere { .. });
    let has_trans = center.iter().any(|&c| c != 0.0);
    if has_rot || has_trans {
        let rot = if has_rot {
            euler_xyz_matrix_f64(rotation_deg)
        } else {
            [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]
        };
        let handled = if has_rot {
            apply_exact_planar_rotation(&mut mesh, &primitive, &rot, center)?
        } else {
            false
        };
        if !handled {
            for pos in mesh.vertices.values_mut() {
                let p = [f64::from(pos[0]), f64::from(pos[1]), f64::from(pos[2])];
                let r = if has_rot { mat_mul_vec3(&rot, p) } else { p };
                let moved = [r[0] + center[0], r[1] + center[1], r[2] + center[2]];
                *pos = to_f32_vec3(moved, "boolean tool vertex")?;
            }
        }
        mesh_model::validate(&mesh)?;
    }

    Ok(mesh)
}

fn compile_select_geometry(args: &Map<String, Value>) -> Result<CompiledVerb> {
    let raw_name = require_str(args, "name")?;
    let clean_name = strip_dollar(raw_name);
    if clean_name.is_empty() {
        return Err("select_geometry requires a non-empty 'name'".into());
    }
    let normal = parse_vec3_f64(args, "normal")?;
    let min_dot = optional_f64(args, "min_dot")?.unwrap_or(0.99);
    let mut extra = Map::new();
    extra.insert("name".into(), json!(clean_name));
    Ok(CompiledVerb {
        commands: vec![DocumentCommand::SelectNormal {
            name: clean_name.to_owned(),
            normal,
            min_dot,
        }],
        extra_metadata: extra,
    })
}

fn any_face_has_holes(mesh: &PolyMesh, faces: &[FaceId]) -> bool {
    faces.iter().any(|fid| {
        mesh.faces
            .get(fid)
            .is_some_and(|f| !f.hole_starts.is_empty())
    })
}

fn compile_extrude_faces(content: &Content, args: &Map<String, Value>) -> Result<CompiledVerb> {
    let target = optional_str(args, "target")?;
    let faces_opt = parse_face_ids_arg(args)?;
    if target.is_some() == faces_opt.is_some() {
        return Err("extrude_faces requires exactly one of 'target' or 'faces'".into());
    }
    let offset_opt = optional_vec3_f64(args, "offset")?;
    let distance_opt = optional_f64(args, "distance")?;
    if offset_opt.is_some() == distance_opt.is_some() {
        return Err("extrude_faces requires exactly one of 'offset' or 'distance'".into());
    }

    let target_ref = target.map(ensure_dollar).transpose()?;
    let resolved_faces = if let Some(ref tref) = target_ref {
        content.resolve_faces(tref)?
    } else {
        faces_opt.clone().unwrap_or_default()
    };
    let has_holes = any_face_has_holes(&content.mesh, &resolved_faces);

    let (offset_f32, normal_distance_f32) = if let Some(off) = offset_opt {
        if off.iter().all(|&x| x == 0.0) {
            return Err("extrude_faces 'offset' must be nonzero".into());
        }
        let off_f32 = to_f32_vec3(off, "extrude offset")?;
        let norm_dist = if has_holes {
            let normal = average_face_normal_f64(&content.mesh, &resolved_faces)?;
            let mag = (off[0] * off[0] + off[1] * off[1] + off[2] * off[2]).sqrt();
            let proj = off[0] * normal[0] + off[1] * normal[1] + off[2] * normal[2];
            if (proj.abs() / mag) > 0.9999 {
                let d = proj as f32;
                if !d.is_finite() || d == 0.0 {
                    return Err("extrude_faces distance exceeds finite f32 range".into());
                }
                Some(d)
            } else {
                None
            }
        } else {
            None
        };
        (off_f32, norm_dist)
    } else {
        let distance = distance_opt.unwrap();
        if distance == 0.0 {
            return Err("extrude_faces 'distance' must be nonzero".into());
        }
        let normal = average_face_normal_f64(&content.mesh, &resolved_faces)?;
        let off_f32 = to_f32_vec3(
            [
                normal[0] * distance,
                normal[1] * distance,
                normal[2] * distance,
            ],
            "extrude offset",
        )?;
        let dist_f32 = distance as f32;
        if !dist_f32.is_finite() || dist_f32 == 0.0 {
            return Err("extrude_faces 'distance' must be finite nonzero f32".into());
        }
        (off_f32, Some(dist_f32))
    };

    let output_prefix = optional_str(args, "output_prefix")?.map(str::to_owned);
    let cmd = if has_holes {
        let distance = normal_distance_f32.ok_or(
            "extrude_faces on holed faces requires 'distance' or a normal-aligned 'offset'",
        )?;
        if let Some(name) = target_ref {
            DocumentCommand::ApplyToSelection {
                name,
                operation: SelectionOperation::ExtrudeRegion {
                    distance,
                    attribute_policy: RegionAttributePolicy::GeneratedCharts,
                },
                output_prefix,
            }
        } else {
            DocumentCommand::Operation {
                operation: Operation::ExtrudeRegion {
                    faces: faces_opt.unwrap(),
                    distance,
                    attribute_policy: RegionAttributePolicy::GeneratedCharts,
                },
                output_prefix,
            }
        }
    } else if let Some(name) = target_ref {
        DocumentCommand::ApplyToSelection {
            name,
            operation: SelectionOperation::Extrude { offset: offset_f32 },
            output_prefix,
        }
    } else {
        DocumentCommand::Operation {
            operation: Operation::Extrude {
                faces: faces_opt.unwrap(),
                offset: offset_f32,
            },
            output_prefix,
        }
    };

    let mut extra = Map::new();
    extra.insert("offset".into(), json!(offset_f32));
    if has_holes {
        extra.insert("kernel_op".into(), json!("extrude_region"));
    }
    Ok(CompiledVerb {
        commands: vec![cmd],
        extra_metadata: extra,
    })
}

fn compile_inset_faces(content: &Content, args: &Map<String, Value>) -> Result<CompiledVerb> {
    let target = optional_str(args, "target")?;
    let faces_opt = parse_face_ids_arg(args)?;
    if target.is_some() == faces_opt.is_some() {
        return Err("inset_faces requires exactly one of 'target' or 'faces'".into());
    }
    let distance = require_f64(args, "distance")?;
    if distance <= 0.0 {
        return Err("inset_faces 'distance' must be positive".into());
    }
    let distance_f32 = distance as f32;
    if !distance_f32.is_finite() || distance_f32 <= 0.0 {
        return Err("inset_faces 'distance' must be finite positive f32".into());
    }
    let depth = optional_f64(args, "depth")?.unwrap_or(0.0);
    let output_prefix = optional_str(args, "output_prefix")?.map(str::to_owned);
    let target_ref = target.map(ensure_dollar).transpose()?;

    let resolved_faces = if let Some(ref tref) = target_ref {
        content.resolve_faces(tref)?
    } else {
        faces_opt.clone().unwrap_or_default()
    };
    if resolved_faces.is_empty() {
        return Err("inset_faces target resolved zero faces".into());
    }

    let has_holes = any_face_has_holes(&content.mesh, &resolved_faces);
    let use_region = resolved_faces.len() > 1 || has_holes;
    let inset_cmd = if let Some(name) = target_ref {
        let operation = if use_region {
            SelectionOperation::InsetRegion {
                distance: distance_f32,
                attribute_policy: RegionAttributePolicy::GeneratedCharts,
            }
        } else {
            SelectionOperation::Inset {
                distance: distance_f32,
            }
        };
        DocumentCommand::ApplyToSelection {
            name,
            operation,
            output_prefix: output_prefix.clone(),
        }
    } else {
        let operation = if use_region {
            Operation::InsetRegion {
                faces: resolved_faces.clone(),
                distance: distance_f32,
                attribute_policy: RegionAttributePolicy::GeneratedCharts,
            }
        } else {
            Operation::Inset {
                face: resolved_faces[0],
                distance: distance_f32,
            }
        };
        DocumentCommand::Operation {
            operation,
            output_prefix: output_prefix.clone(),
        }
    };

    let inset_role = match &output_prefix {
        Some(p) => format!("{p}.inset"),
        None => "inset".to_owned(),
    };
    let rim_role = match &output_prefix {
        Some(p) => format!("{p}.rim"),
        None => "rim".to_owned(),
    };

    let mut commands = vec![inset_cmd];
    let mut role_names = vec![inset_role.clone(), rim_role];

    if depth != 0.0 {
        let extrude_prefix = match &output_prefix {
            Some(p) => format!("{p}_extrude"),
            None => "inset_extrude".to_owned(),
        };
        let extrude_op = if has_holes {
            let depth_f32 = depth as f32;
            if !depth_f32.is_finite() || depth_f32 == 0.0 {
                return Err("inset_faces 'depth' must be finite nonzero f32".into());
            }
            SelectionOperation::ExtrudeRegion {
                distance: depth_f32,
                attribute_policy: RegionAttributePolicy::GeneratedCharts,
            }
        } else {
            let normal = average_face_normal_f64(&content.mesh, &resolved_faces)?;
            let offset = to_f32_vec3(
                [normal[0] * depth, normal[1] * depth, normal[2] * depth],
                "inset depth offset",
            )?;
            SelectionOperation::Extrude { offset }
        };
        commands.push(DocumentCommand::ApplyToSelection {
            name: format!("${inset_role}"),
            operation: extrude_op,
            output_prefix: Some(extrude_prefix.clone()),
        });
        role_names.push(format!("{extrude_prefix}.cap"));
        role_names.push(format!("{extrude_prefix}.sides"));
    }

    let mut extra = Map::new();
    extra.insert("output_roles".into(), json!(role_names));
    if use_region {
        extra.insert("kernel_op".into(), json!("inset_region"));
    }
    Ok(CompiledVerb {
        commands,
        extra_metadata: extra,
    })
}

fn try_plan_bevel_component(
    mesh: &PolyMesh,
    edges: &[EdgeId],
    width: f32,
    segments: u32,
    need_mesh: bool,
) -> Option<(Operation, &'static str, Option<PolyMesh>)> {
    if edges.is_empty() {
        return None;
    }

    // Cheap O(|F| + |E|) precondition scan so we never invoke `mesh_model::plan` on
    // kernel variants guaranteed to reject (e.g. >64 edges, holed incident faces,
    // non-trivalent/creased endpoints, width >= 0.5*edge_len, or non-orthogonal planes).
    let mut affected_verts: BTreeSet<VertexId> = BTreeSet::new();
    let mut selected_pairs: BTreeSet<[VertexId; 2]> = BTreeSet::new();
    for eid in edges {
        if let Some(edge) = mesh.edges.get(eid) {
            affected_verts.insert(edge.vertices[0]);
            affected_verts.insert(edge.vertices[1]);
            selected_pairs.insert(edge_key(edge.vertices));
        }
    }
    let mut any_incident_hole = false;
    let mut any_incident_quad_diag = false;
    let mut face_deg: HashMap<VertexId, usize> = HashMap::with_capacity(affected_verts.len());
    let mut selected_edge_faces: HashMap<[VertexId; 2], Vec<FaceId>> =
        HashMap::with_capacity(selected_pairs.len());
    for (&fid, face) in &mesh.faces {
        let mut touches = false;
        for &v in &face.vertices {
            if affected_verts.contains(&v) {
                touches = true;
                *face_deg.entry(v).or_default() += 1;
            }
        }
        if touches {
            if !face.hole_starts.is_empty() {
                any_incident_hole = true;
            }
            if face.quad_diagonal.is_some() {
                any_incident_quad_diag = true;
            }
            if let Ok(pairs) = face.boundary_corner_pairs() {
                for (i, j) in pairs {
                    let ek = edge_key([face.vertices[i], face.vertices[j]]);
                    if selected_pairs.contains(&ek) {
                        selected_edge_faces.entry(ek).or_default().push(fid);
                    }
                }
            }
        }
    }
    let mut edge_deg: HashMap<VertexId, usize> = HashMap::with_capacity(affected_verts.len());
    let mut any_incident_crease = false;
    let mut any_incident_seam = false;
    let mut bevel_width_ok = true;
    let width_f64 = f64::from(width);
    let single_selected = selected_pairs.len() == 1;
    for edge in mesh.edges.values() {
        let mut touches = false;
        for v in edge.vertices {
            if affected_verts.contains(&v) {
                touches = true;
                *edge_deg.entry(v).or_default() += 1;
            }
        }
        if touches {
            if edge.crease != 0.0 {
                any_incident_crease = true;
            }
            if edge.seam {
                any_incident_seam = true;
            }
            if bevel_width_ok
                && !(single_selected && selected_pairs.contains(&edge_key(edge.vertices)))
                && let (Some(pa), Some(pb)) = (
                    mesh.vertices.get(&edge.vertices[0]),
                    mesh.vertices.get(&edge.vertices[1]),
                )
            {
                let d = [
                    f64::from(pb[0]) - f64::from(pa[0]),
                    f64::from(pb[1]) - f64::from(pa[1]),
                    f64::from(pb[2]) - f64::from(pa[2]),
                ];
                let len = dot_f64(d, d).sqrt();
                if width_f64 >= 0.5 * len {
                    bevel_width_ok = false;
                }
            }
        }
    }
    let all_trivalent = affected_verts
        .iter()
        .all(|v| face_deg.get(v) == Some(&3) && edge_deg.get(v) == Some(&3));
    let all_trivalent_no_crease = !any_incident_crease && all_trivalent;
    let all_interior = selected_pairs.iter().all(|ek| {
        selected_edge_faces
            .get(ek)
            .is_some_and(|adj| adj.len() == 2)
    });
    let within_8192 = mesh.vertices.len() <= 8192 && mesh.faces.len() <= 8192;

    let mut candidates: Vec<(Operation, &'static str)> = Vec::with_capacity(4);
    if segments == 1 {
        if edges.len() <= 64 && within_8192 && !any_incident_hole && all_trivalent_no_crease {
            candidates.push((
                Operation::ConnectedBevel {
                    edges: edges.to_vec(),
                    width,
                },
                "connected_bevel",
            ));
        }
        if edges.len() <= 256
            && all_trivalent
            && bevel_width_ok
            && all_interior
            && !any_incident_quad_diag
        {
            let mut normal_cache: HashMap<FaceId, Option<[f64; 3]>> = HashMap::new();
            let all_ortho = selected_pairs.iter().all(|ek| {
                let Some(adj) = selected_edge_faces.get(ek) else {
                    return false;
                };
                if adj.len() != 2 {
                    return false;
                }
                let n0 = *normal_cache
                    .entry(adj[0])
                    .or_insert_with(|| face_normal_f64(mesh, adj[0]).ok());
                let n1 = *normal_cache
                    .entry(adj[1])
                    .or_insert_with(|| face_normal_f64(mesh, adj[1]).ok());
                match (n0, n1) {
                    (Some(a), Some(b)) => dot_f64(a, b).abs() <= 1e-5,
                    _ => false,
                }
            });
            if all_ortho {
                candidates.push((
                    Operation::BevelEdges {
                        edges: edges.to_vec(),
                        width,
                    },
                    "bevel_edges",
                ));
            }
        }
        if edges.len() <= 256
            && all_trivalent
            && bevel_width_ok
            && all_interior
            && !any_incident_hole
            && !any_incident_quad_diag
        {
            candidates.push((
                Operation::ChamferNetwork {
                    edges: edges.to_vec(),
                    width,
                },
                "chamfer_network",
            ));
        }
        if edges.len() <= 64 && !any_incident_hole && !any_incident_crease && !any_incident_seam {
            candidates.push((
                Operation::LocalBevel {
                    edges: edges.to_vec(),
                    width,
                    segments: 1,
                },
                "local_bevel",
            ));
        }
    } else {
        if edges.len() <= 64 && within_8192 && !any_incident_hole && all_trivalent_no_crease {
            candidates.push((
                Operation::RoundedBevel {
                    edges: edges.to_vec(),
                    width,
                    segments,
                },
                "rounded_bevel",
            ));
        }
        if edges.len() <= 64
            && edges.len() * (segments as usize) <= 512
            && !any_incident_hole
            && !any_incident_crease
            && !any_incident_seam
        {
            candidates.push((
                Operation::LocalBevel {
                    edges: edges.to_vec(),
                    width,
                    segments,
                },
                "local_bevel",
            ));
        }
    }
    for (op, name) in candidates {
        if need_mesh {
            if let Ok((_plan, next_mesh)) = mesh_model::plan_and_evaluate(mesh, &op) {
                return Some((op, name, Some(next_mesh)));
            }
        } else if mesh_model::plan(mesh, &op).is_ok() {
            return Some((op, name, None));
        }
    }
    None
}

fn filter_trivalent_edges(mesh: &PolyMesh, edges: &[EdgeId]) -> Vec<EdgeId> {
    let mut edge_deg: HashMap<VertexId, usize> = HashMap::with_capacity(mesh.vertices.len());
    for edge in mesh.edges.values() {
        for v in edge.vertices {
            *edge_deg.entry(v).or_default() += 1;
        }
    }
    let mut face_deg: HashMap<VertexId, usize> = HashMap::with_capacity(mesh.vertices.len());
    for face in mesh.faces.values() {
        for &v in &face.vertices {
            *face_deg.entry(v).or_default() += 1;
        }
    }
    edges
        .iter()
        .copied()
        .filter(|eid| {
            mesh.edges.get(eid).is_some_and(|e| {
                e.crease == 0.0
                    && e.vertices
                        .iter()
                        .all(|v| edge_deg.get(v) == Some(&3) && face_deg.get(v) == Some(&3))
            })
        })
        .collect()
}

fn face_edge_neighbor(
    face: &mesh_model::PolyFace,
    v: VertexId,
    other: VertexId,
) -> Option<VertexId> {
    let pairs = face.boundary_corner_pairs().ok()?;
    for (i, j) in pairs {
        let a = face.vertices[i];
        let b = face.vertices[j];
        if a == v && b != other {
            return Some(b);
        }
        if b == v && a != other {
            return Some(a);
        }
    }
    None
}

fn try_plan_prismatic_subset(
    mesh: &PolyMesh,
    edges: &[EdgeId],
    width: f32,
    segments: u32,
    need_mesh: bool,
) -> Option<(Operation, &'static str, usize, Option<PolyMesh>)> {
    if edges.is_empty()
        || mesh.vertices.len() > 8192
        || mesh.faces.len() > 8192
        || !width.is_finite()
        || width <= 0.0
        || !(1..=16).contains(&segments)
    {
        return None;
    }

    // Build one O(|F| + |E|) incidence map and pre-filter candidates in O(1)/edge
    // matching `mesh_model::bevel_profile` preconditions so we batch up to 32
    // endpoint-disjoint edges in a single kernel call instead of probing one-by-one.
    let mut edge_faces: HashMap<[VertexId; 2], Vec<FaceId>> =
        HashMap::with_capacity(mesh.edges.len());
    let mut vertex_faces: HashMap<VertexId, Vec<FaceId>> =
        HashMap::with_capacity(mesh.vertices.len());
    for (&fid, face) in &mesh.faces {
        for &v in &face.vertices {
            vertex_faces.entry(v).or_default().push(fid);
        }
        if let Ok(pairs) = face.boundary_corner_pairs() {
            for (i, j) in pairs {
                edge_faces
                    .entry(edge_key([face.vertices[i], face.vertices[j]]))
                    .or_default()
                    .push(fid);
            }
        }
    }
    let mut vertex_edges: HashMap<VertexId, Vec<&mesh_model::PolyEdge>> =
        HashMap::with_capacity(mesh.vertices.len());
    for edge in mesh.edges.values() {
        for v in edge.vertices {
            vertex_edges.entry(v).or_default().push(edge);
        }
    }

    let mut face_normal_cache: HashMap<FaceId, Option<[f64; 3]>> = HashMap::new();
    let mut get_planar_normal = |fid: FaceId| -> Option<[f64; 3]> {
        if let Some(&cached) = face_normal_cache.get(&fid) {
            return cached;
        }
        let computed = (|| -> Option<[f64; 3]> {
            let f = mesh.faces.get(&fid)?;
            let o = mesh.vertices.get(&f.vertices[0])?;
            let o64 = [f64::from(o[0]), f64::from(o[1]), f64::from(o[2])];
            let pairs = f.boundary_corner_pairs().ok()?;
            let mut n = [0.0f64; 3];
            for (i, j) in pairs {
                let pa = mesh.vertices.get(&f.vertices[i])?;
                let pb = mesh.vertices.get(&f.vertices[j])?;
                let da = [
                    f64::from(pa[0]) - o64[0],
                    f64::from(pa[1]) - o64[1],
                    f64::from(pa[2]) - o64[2],
                ];
                let db = [
                    f64::from(pb[0]) - o64[0],
                    f64::from(pb[1]) - o64[1],
                    f64::from(pb[2]) - o64[2],
                ];
                let c = cross_f64(da, db);
                n[0] += c[0];
                n[1] += c[1];
                n[2] += c[2];
            }
            let n_len = dot_f64(n, n).sqrt();
            if !n_len.is_finite() || n_len <= 0.0 {
                return None;
            }
            let nu = [n[0] / n_len, n[1] / n_len, n[2] / n_len];
            let mut extent = 0.0f64;
            for &vid in &f.vertices {
                let pv = mesh.vertices.get(&vid)?;
                let dv = [
                    f64::from(pv[0]) - o64[0],
                    f64::from(pv[1]) - o64[1],
                    f64::from(pv[2]) - o64[2],
                ];
                extent = extent.max(dot_f64(dv, dv).sqrt());
            }
            let tol = extent.max(1e-20) * 1e-6;
            for &vid in &f.vertices {
                let pv = mesh.vertices.get(&vid)?;
                let dv = [
                    f64::from(pv[0]) - o64[0],
                    f64::from(pv[1]) - o64[1],
                    f64::from(pv[2]) - o64[2],
                ];
                if dot_f64(dv, nu).abs() > tol {
                    return None;
                }
            }
            Some(nu)
        })();
        face_normal_cache.insert(fid, computed);
        computed
    };

    let width_f64 = f64::from(width);
    let mut passing = Vec::new();
    for &eid in edges {
        let Some(edge) = mesh.edges.get(&eid) else {
            continue;
        };
        let ek = edge_key(edge.vertices);
        let Some(adj) = edge_faces.get(&ek) else {
            continue;
        };
        if adj.len() != 2 {
            continue;
        }
        let (f1, f2) = (adj[0], adj[1]);
        let first = &mesh.faces[&f1];
        let second = &mesh.faces[&f2];
        if !first.hole_starts.is_empty() || !second.hole_starts.is_empty() {
            continue;
        }
        let Ok(first_pairs) = first.boundary_corner_pairs() else {
            continue;
        };
        let Some((a, b)) = first_pairs.into_iter().find_map(|(i, j)| {
            let va = first.vertices[i];
            let vb = first.vertices[j];
            (edge_key([va, vb]) == ek).then_some((va, vb))
        }) else {
            continue;
        };
        let (Some(pa), Some(pb)) = (mesh.vertices.get(&a), mesh.vertices.get(&b)) else {
            continue;
        };
        let edge_vec = [
            f64::from(pb[0]) - f64::from(pa[0]),
            f64::from(pb[1]) - f64::from(pa[1]),
            f64::from(pb[2]) - f64::from(pa[2]),
        ];
        let edge_len = dot_f64(edge_vec, edge_vec).sqrt();
        if !edge_len.is_finite() || edge_len <= 0.0 {
            continue;
        }
        let axis = [
            edge_vec[0] / edge_len,
            edge_vec[1] / edge_len,
            edge_vec[2] / edge_len,
        ];

        let mut dirs = [([0.0f64; 3], [0.0f64; 3]); 2];
        let mut endpoints_ok = true;
        for (idx, (v, other)) in [(a, b), (b, a)].into_iter().enumerate() {
            let (Some(inc_faces), Some(inc_edges)) = (vertex_faces.get(&v), vertex_edges.get(&v))
            else {
                endpoints_ok = false;
                break;
            };
            if inc_faces.len() != 3
                || inc_edges.len() != 3
                || inc_edges.iter().any(|e| e.crease != 0.0)
            {
                endpoints_ok = false;
                break;
            }
            let Some(&cap_id) = inc_faces.iter().find(|&&fid| fid != f1 && fid != f2) else {
                endpoints_ok = false;
                break;
            };
            let Some(cap_n) = get_planar_normal(cap_id) else {
                endpoints_ok = false;
                break;
            };
            if dot_f64(cap_n, axis).abs() < 1.0 - 1e-5 {
                endpoints_ok = false;
                break;
            }
            let (Some(u), Some(w)) = (
                face_edge_neighbor(first, v, other),
                face_edge_neighbor(second, v, other),
            ) else {
                endpoints_ok = false;
                break;
            };
            let (Some(pv), Some(pu), Some(pw)) = (
                mesh.vertices.get(&v),
                mesh.vertices.get(&u),
                mesh.vertices.get(&w),
            ) else {
                endpoints_ok = false;
                break;
            };
            let du = [
                f64::from(pu[0]) - f64::from(pv[0]),
                f64::from(pu[1]) - f64::from(pv[1]),
                f64::from(pu[2]) - f64::from(pv[2]),
            ];
            let dw = [
                f64::from(pw[0]) - f64::from(pv[0]),
                f64::from(pw[1]) - f64::from(pv[1]),
                f64::from(pw[2]) - f64::from(pv[2]),
            ];
            let lu = dot_f64(du, du).sqrt();
            let lw = dot_f64(dw, dw).sqrt();
            if !lu.is_finite() || !lw.is_finite() || lu <= 0.0 || lw <= 0.0 {
                endpoints_ok = false;
                break;
            }
            if width_f64 >= 0.5 * lu.min(lw) {
                endpoints_ok = false;
                break;
            }
            let un = [du[0] / lu, du[1] / lu, du[2] / lu];
            let wn = [dw[0] / lw, dw[1] / lw, dw[2] / lw];
            if dot_f64(un, axis).abs() > 1e-5 || dot_f64(wn, axis).abs() > 1e-5 {
                endpoints_ok = false;
                break;
            }
            dirs[idx] = (un, wn);
        }
        if !endpoints_ok {
            continue;
        }
        let matching_ends = (0..3).all(|k| {
            (dirs[0].0[k] - dirs[1].0[k]).abs() <= 1e-5
                && (dirs[0].1[k] - dirs[1].1[k]).abs() <= 1e-5
        });
        if !matching_ends {
            continue;
        }
        let cos = dot_f64(dirs[0].0, dirs[0].1).clamp(-1.0, 1.0);
        if !(-0.98..0.98).contains(&cos) {
            continue;
        }
        let (Some(n1), Some(n2)) = (get_planar_normal(f1), get_planar_normal(f2)) else {
            continue;
        };
        let d1 = dot_f64(dirs[0].0, n2);
        let d2 = dot_f64(dirs[0].1, n1);
        if d1.abs() < 1e-6 || d2.abs() < 1e-6 || d1.signum() != d2.signum() {
            continue;
        }
        passing.push(eid);
    }

    if passing.is_empty() {
        return None;
    }

    // Fast path: greedily select up to 32 endpoint-disjoint passing edges and run ONE batch call.
    let mut batch = Vec::with_capacity(passing.len().min(32));
    let mut used_verts = BTreeSet::new();
    for &eid in &passing {
        if batch.len() >= 32 {
            break;
        }
        let edge = &mesh.edges[&eid];
        if edge.vertices.iter().any(|v| used_verts.contains(v)) {
            continue;
        }
        used_verts.extend(edge.vertices);
        batch.push(eid);
    }
    let batch_count = batch.len();
    let batch_op = Operation::PrismaticBevel {
        edges: batch,
        width,
        segments,
        attribute_policy: BevelAttributePolicy::GeneratedCharts,
    };
    if need_mesh {
        if let Ok((_plan, next_mesh)) = mesh_model::plan_and_evaluate(mesh, &batch_op) {
            return Some((batch_op, "prismatic_bevel", batch_count, Some(next_mesh)));
        }
    } else if mesh_model::plan(mesh, &batch_op).is_ok() {
        return Some((batch_op, "prismatic_bevel", batch_count, None));
    }

    // Fallback: only if the batch unexpectedly failed (e.g. nearby edges interfering or UV support),
    // probe the pre-filtered `passing` candidates individually.
    if batch_count == 1 && passing.len() == 1 {
        return None;
    }
    let mut chosen = Vec::new();
    let mut fallback_verts = BTreeSet::new();
    for &eid in &passing {
        if chosen.len() >= 32 {
            break;
        }
        let edge = &mesh.edges[&eid];
        if edge.vertices.iter().any(|v| fallback_verts.contains(v)) {
            continue;
        }
        let single = Operation::PrismaticBevel {
            edges: vec![eid],
            width,
            segments,
            attribute_policy: BevelAttributePolicy::GeneratedCharts,
        };
        if mesh_model::plan(mesh, &single).is_ok() {
            fallback_verts.extend(edge.vertices);
            chosen.push(eid);
        }
    }
    if chosen.is_empty() {
        return None;
    }
    let count = chosen.len();
    let op = Operation::PrismaticBevel {
        edges: chosen,
        width,
        segments,
        attribute_policy: BevelAttributePolicy::GeneratedCharts,
    };
    if need_mesh {
        let (_plan, next_mesh) = mesh_model::plan_and_evaluate(mesh, &op).ok()?;
        Some((op, "prismatic_bevel", count, Some(next_mesh)))
    } else if count == 1 {
        Some((op, "prismatic_bevel", 1, None))
    } else {
        let _plan = mesh_model::plan(mesh, &op).ok()?;
        Some((op, "prismatic_bevel", count, None))
    }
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

fn mesh_aabb(mesh: &PolyMesh) -> Option<([f64; 3], [f64; 3])> {
    let mut iter = mesh.vertices.values();
    let first = iter.next()?;
    let mut min = [
        f64::from(first[0]),
        f64::from(first[1]),
        f64::from(first[2]),
    ];
    let mut max = min;
    for p in iter {
        for k in 0..3 {
            let v = f64::from(p[k]);
            min[k] = min[k].min(v);
            max[k] = max[k].max(v);
        }
    }
    Some((min, max))
}

enum BevelTarget {
    All,
    Faces(Vec<FaceId>),
    Edges(Vec<EdgeId>),
}

/// Cheap O(N^2) geometric pre-check matching `Operation::Inset` requirements (strictly convex
/// simple polygon with every offset corner strictly inside all half-planes and no collapsed edge).
fn can_simple_inset(
    mesh: &PolyMesh,
    face: &mesh_model::PolyFace,
    n_face: [f64; 3],
    distance: f64,
) -> bool {
    if !face.hole_starts.is_empty()
        || face.vertices.len() < 3
        || !distance.is_finite()
        || distance <= 0.0
    {
        return false;
    }
    let n = face.vertices.len();
    let Some(p0_raw) = mesh.vertices.get(&face.vertices[0]) else {
        return false;
    };
    let Some(p1_raw) = mesh.vertices.get(&face.vertices[1]) else {
        return false;
    };
    let p0 = [
        f64::from(p0_raw[0]),
        f64::from(p0_raw[1]),
        f64::from(p0_raw[2]),
    ];
    let e1 = [
        f64::from(p1_raw[0]) - p0[0],
        f64::from(p1_raw[1]) - p0[1],
        f64::from(p1_raw[2]) - p0[2],
    ];
    let e1_len = dot_f64(e1, e1).sqrt();
    if !e1_len.is_finite() || e1_len <= 1e-12 {
        return false;
    }
    let u = [e1[0] / e1_len, e1[1] / e1_len, e1[2] / e1_len];
    let v = cross_f64(n_face, u);

    let mut pts = Vec::with_capacity(n);
    for &vid in &face.vertices {
        let Some(pr) = mesh.vertices.get(&vid) else {
            return false;
        };
        let d = [
            f64::from(pr[0]) - p0[0],
            f64::from(pr[1]) - p0[1],
            f64::from(pr[2]) - p0[2],
        ];
        pts.push([dot_f64(d, u), dot_f64(d, v)]);
    }

    let mut inner = Vec::with_capacity(n);
    for i in 0..n {
        let a = pts[(i + n - 1) % n];
        let b = pts[i];
        let c = pts[(i + 1) % n];
        let ab = [b[0] - a[0], b[1] - a[1]];
        let bc = [c[0] - b[0], c[1] - b[1]];
        // Strictly convex CCW corner check.
        if ab[0] * bc[1] - ab[1] * bc[0] <= 0.0 {
            return false;
        }
        let lab = (ab[0] * ab[0] + ab[1] * ab[1]).sqrt();
        let lbc = (bc[0] * bc[0] + bc[1] * bc[1]).sqrt();
        if lab <= 0.0 || lbc <= 0.0 {
            return false;
        }
        let na = [-ab[1] / lab, ab[0] / lab];
        let nb = [-bc[1] / lbc, bc[0] / lbc];
        let denom = 1.0 + na[0] * nb[0] + na[1] * nb[1];
        if denom <= 1e-12 {
            return false;
        }
        let q = [
            b[0] + distance * (na[0] + nb[0]) / denom,
            b[1] + distance * (na[1] + nb[1]) / denom,
        ];
        for j in 0..n {
            let x = pts[j];
            let y = pts[(j + 1) % n];
            let inside = (y[0] - x[0]) * (q[1] - x[1]) - (y[1] - x[1]) * (q[0] - x[0]);
            if inside <= 0.0 {
                return false;
            }
        }
        inner.push(q);
    }
    // Reject if any inset edge collapses or reverses relative to its source edge.
    for i in 0..n {
        let j = (i + 1) % n;
        let orig = [pts[j][0] - pts[i][0], pts[j][1] - pts[i][1]];
        let ins = [inner[j][0] - inner[i][0], inner[j][1] - inner[i][1]];
        if orig[0] * ins[0] + orig[1] * ins[1] <= 0.0 {
            return false;
        }
    }
    true
}

fn try_plan_planar_cap_chamfers(
    mesh: &PolyMesh,
    target: &BevelTarget,
    width: f32,
    output_prefix: Option<&str>,
) -> Option<CompiledVerb> {
    let mut incidence: BTreeMap<[VertexId; 2], Vec<FaceId>> = BTreeMap::new();
    let mut face_geom: BTreeMap<FaceId, (f64, [f64; 3])> = BTreeMap::new();
    for (&fid, face) in &mesh.faces {
        if let Ok(geom) = face_area_and_normal_f64(mesh, fid) {
            face_geom.insert(fid, geom);
        }
        let Ok(pairs) = face.boundary_corner_pairs() else {
            return None;
        };
        for (i, j) in pairs {
            incidence
                .entry(edge_key([face.vertices[i], face.vertices[j]]))
                .or_default()
                .push(fid);
        }
    }

    let outer_edge_outward = |m: &PolyMesh, a: VertexId, b: VertexId, n_face: [f64; 3]| {
        let pa = m.vertices.get(&a)?;
        let pb = m.vertices.get(&b)?;
        let e = [
            f64::from(pb[0]) - f64::from(pa[0]),
            f64::from(pb[1]) - f64::from(pa[1]),
            f64::from(pb[2]) - f64::from(pa[2]),
        ];
        let e_unit = normalize_f64(e, "cap edge").ok()?;
        normalize_f64(cross_f64(e_unit, n_face), "cap outward").ok()
    };

    let mut candidate_faces: Vec<FaceId> = match target {
        BevelTarget::Faces(fids) => {
            let unique: BTreeSet<FaceId> = fids.iter().copied().collect();
            unique
                .into_iter()
                .filter(|fid| {
                    mesh.faces
                        .get(fid)
                        .is_some_and(|f| f.quad_diagonal.is_none() && face_outer_ring(f).len() >= 3)
                })
                .collect()
        }
        BevelTarget::Edges(eids) => {
            let target_keys: BTreeSet<[VertexId; 2]> = eids
                .iter()
                .filter_map(|eid| mesh.edges.get(eid).map(|e| edge_key(e.vertices)))
                .collect();
            if target_keys.is_empty() {
                return None;
            }
            let mut matched = Vec::new();
            let mut covered: BTreeSet<[VertexId; 2]> = BTreeSet::new();
            for (&fid, face) in &mesh.faces {
                if face.quad_diagonal.is_some() {
                    continue;
                }
                let outer = face_outer_ring(face);
                if outer.len() < 3 {
                    continue;
                }
                let all_match = (0..outer.len()).all(|i| {
                    target_keys.contains(&edge_key([outer[i], outer[(i + 1) % outer.len()]]))
                });
                if all_match {
                    for i in 0..outer.len() {
                        covered.insert(edge_key([outer[i], outer[(i + 1) % outer.len()]]));
                    }
                    matched.push(fid);
                }
            }
            if matched.is_empty() || covered != target_keys {
                return None;
            }
            matched
        }
        BevelTarget::All => {
            let mut matched = Vec::new();
            for (&fid, face) in &mesh.faces {
                if face.quad_diagonal.is_some() {
                    continue;
                }
                let outer = face_outer_ring(face);
                if outer.len() < 3 || (outer.len() == 4 && face.hole_starts.is_empty()) {
                    continue;
                }
                let Some(&(_area, n_face)) = face_geom.get(&fid) else {
                    continue;
                };
                let mut valid_cap = true;
                for i in 0..outer.len() {
                    let a = outer[i];
                    let b = outer[(i + 1) % outer.len()];
                    let Some(adj) = incidence.get(&edge_key([a, b])) else {
                        valid_cap = false;
                        break;
                    };
                    if adj.len() != 2 {
                        valid_cap = false;
                        break;
                    }
                    let other_fid = if adj[0] == fid { adj[1] } else { adj[0] };
                    let Some(&(_, n_other)) = face_geom.get(&other_fid) else {
                        valid_cap = false;
                        break;
                    };
                    let Some(outward) = outer_edge_outward(mesh, a, b, n_face) else {
                        valid_cap = false;
                        break;
                    };
                    if dot_f64(n_face, n_other).abs() >= 0.05 || dot_f64(n_other, outward) <= 0.95 {
                        valid_cap = false;
                        break;
                    }
                }
                if valid_cap {
                    matched.push(fid);
                }
            }
            matched
        }
    };

    if candidate_faces.is_empty() {
        return None;
    }

    candidate_faces.sort_by(|a, b| {
        let fa = &mesh.faces[a];
        let fb = &mesh.faces[b];
        let holes_a = !fa.hole_starts.is_empty();
        let holes_b = !fb.hole_starts.is_empty();
        let len_a = face_outer_ring(fa).len();
        let len_b = face_outer_ring(fb).len();
        let (area_a, na) = face_geom.get(a).copied().unwrap_or((0.0, [0.0; 3]));
        let (area_b, nb) = face_geom.get(b).copied().unwrap_or((0.0, [0.0; 3]));
        holes_b
            .cmp(&holes_a)
            .then_with(|| len_b.cmp(&len_a))
            .then_with(|| {
                if (area_a - area_b).abs() > 1e-6 {
                    area_b.total_cmp(&area_a)
                } else {
                    std::cmp::Ordering::Equal
                }
            })
            .then_with(|| nb[2].total_cmp(&na[2]))
            .then_with(|| a.cmp(b))
    });

    let mut working = mesh.clone();
    let mut used_outer_verts: BTreeSet<VertexId> = BTreeSet::new();
    let mut planned: Vec<(Operation, Operation, usize)> = Vec::new();
    // Reuse initial `incidence` for cap 0; only rebuild after `working` mutates.
    let mut adj_map = incidence;
    let mut adj_dirty = false;

    for &fid in &candidate_faces {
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
        let Ok(n_face) = face_normal_f64(&working, fid) else {
            continue;
        };

        // Record adjacent wall normals before chamfering to ensure every wall is convex and stays uninverted.
        if adj_dirty {
            adj_map.clear();
            let mut adj_valid = true;
            for (&wfid, wface) in &working.faces {
                let Ok(pairs) = wface.boundary_corner_pairs() else {
                    adj_valid = false;
                    break;
                };
                for (i, j) in pairs {
                    adj_map
                        .entry(edge_key([wface.vertices[i], wface.vertices[j]]))
                        .or_default()
                        .push(wfid);
                }
            }
            if !adj_valid {
                continue;
            }
            adj_dirty = false;
        }
        let mut adjacent_walls: Vec<(FaceId, [f64; 3])> = Vec::new();
        let mut seen_walls: BTreeSet<FaceId> = BTreeSet::new();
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
            let Ok(n_other) = face_normal_f64(&working, other_fid) else {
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

        let Some(bbox_before) = mesh_aabb(&working) else {
            continue;
        };

        // Step A: Inset the planar cap face (skip simple `Inset` when pre-check shows `InsetRegion` is needed).
        // For holed caps, inset ONLY the outer boundary ring so interior holes stay untouched at authored positions/diameters.
        let use_simple_inset =
            !has_holes && can_simple_inset(&working, face, n_face, f64::from(width));
        let region_policy = if has_holes {
            RegionAttributePolicy::GeneratedChartsOuterOnly
        } else {
            RegionAttributePolicy::GeneratedCharts
        };
        let inset_candidates: Vec<Operation> = if use_simple_inset {
            vec![
                Operation::Inset {
                    face: fid,
                    distance: width,
                },
                Operation::InsetRegion {
                    faces: vec![fid],
                    distance: width,
                    attribute_policy: region_policy,
                },
            ]
        } else {
            vec![Operation::InsetRegion {
                faces: vec![fid],
                distance: width,
                attribute_policy: region_policy,
            }]
        };

        let mut step_a = None;
        for op in inset_candidates {
            if let Ok((_plan, next_mesh)) = mesh_model::plan_and_evaluate(&working, &op) {
                step_a = Some((op, next_mesh));
                break;
            }
        }
        let Some((inset_op, after_inset)) = step_a else {
            continue;
        };

        // Step B: Translate ONLY the original outer perimeter vertices inward along -n_face * width.
        let Ok(offset) = to_f32_vec3(
            [
                -n_face[0] * f64::from(width),
                -n_face[1] * f64::from(width),
                -n_face[2] * f64::from(width),
            ],
            "planar cap chamfer offset",
        ) else {
            continue;
        };
        let transform_op = Operation::Transform {
            vertices: outer_verts.clone(),
            matrix: IDENTITY_F32,
            offset,
        };
        let Ok((_transform_plan, after_transform)) =
            mesh_model::plan_and_evaluate(&after_inset, &transform_op)
        else {
            continue;
        };
        let Some(bbox_after) = mesh_aabb(&after_transform) else {
            continue;
        };
        let bbox_preserved = (0..3).all(|k| {
            bbox_after.0[k] >= bbox_before.0[k] - 1e-4 && bbox_after.1[k] <= bbox_before.1[k] + 1e-4
        });
        if !bbox_preserved {
            continue;
        }
        let walls_preserved = adjacent_walls.iter().all(|&(wfid, old_n)| {
            face_normal_f64(&after_transform, wfid).is_ok_and(|new_n| dot_f64(old_n, new_n) > 0.99)
        });
        if !walls_preserved {
            continue;
        }

        working = after_transform;
        adj_dirty = true;
        used_outer_verts.extend(outer_verts.iter().copied());
        planned.push((inset_op, transform_op, outer_verts.len()));
    }

    if planned.is_empty()
        || (matches!(target, BevelTarget::Edges(_)) && planned.len() != candidate_faces.len())
    {
        return None;
    }

    let chamfered_caps = planned.len();
    let mut commands = Vec::with_capacity(chamfered_caps * 2);
    let mut inset_roles = Vec::with_capacity(chamfered_caps);
    let mut beveled_edge_count = 0usize;

    for (idx, (inset_op, transform_op, edge_count)) in planned.into_iter().enumerate() {
        let cap_prefix = match (output_prefix, chamfered_caps) {
            (Some(p), 1) => p.to_owned(),
            (Some(p), _) => format!("{p}_cap{}", idx + 1),
            (None, _) => format!("_chamfer_cap{}", idx + 1),
        };
        inset_roles.push(format!("{cap_prefix}.inset"));
        beveled_edge_count += edge_count;
        commands.push(DocumentCommand::Operation {
            operation: inset_op,
            output_prefix: Some(cap_prefix),
        });
        commands.push(DocumentCommand::Operation {
            operation: transform_op,
            output_prefix: None,
        });
    }

    let mut extra = Map::new();
    extra.insert("kernel_op".into(), json!("planar_cap_chamfer"));
    extra.insert("chamfered_caps".into(), json!(chamfered_caps));
    extra.insert("inset_roles".into(), json!(inset_roles));
    extra.insert("beveled_edge_count".into(), json!(beveled_edge_count));
    extra.insert("segments".into(), json!(1));
    Some(CompiledVerb {
        commands,
        extra_metadata: extra,
    })
}

fn compile_bevel_edges(content: &Content, args: &Map<String, Value>) -> Result<CompiledVerb> {
    let width = require_f64(args, "width")?;
    if width <= 0.0 {
        return Err("bevel_edges 'width' must be positive".into());
    }
    let width_f32 = width as f32;
    if !width_f32.is_finite() || width_f32 <= 0.0 {
        return Err("bevel_edges 'width' must be finite positive f32".into());
    }
    let segments = optional_u32(args, "segments")?.unwrap_or(1);
    if !(1..=16).contains(&segments) {
        return Err("bevel_edges 'segments' must be in 1..=16".into());
    }
    let output_prefix = optional_str(args, "output_prefix")?.map(str::to_owned);

    let (bevel_target, edges, allow_partial_filter): (BevelTarget, Vec<EdgeId>, bool) =
        match optional_str(args, "target")? {
            None | Some("all") | Some("$all") => (
                BevelTarget::All,
                find_sharp_edges(&content.mesh, None)?,
                true,
            ),
            Some(target_name) => {
                let entities = resolve_named_entities(content, target_name)?;
                if entities.iter().all(|e| matches!(e, EntityRef::Edge(_))) {
                    let edge_ids: Vec<EdgeId> = entities
                        .into_iter()
                        .filter_map(|e| match e {
                            EntityRef::Edge(id) => Some(id),
                            _ => None,
                        })
                        .collect();
                    (BevelTarget::Edges(edge_ids.clone()), edge_ids, false)
                } else if entities.iter().all(|e| matches!(e, EntityRef::Face(_))) {
                    let face_ids: Vec<FaceId> = entities
                        .into_iter()
                        .filter_map(|e| match e {
                            EntityRef::Face(id) => Some(id),
                            _ => None,
                        })
                        .collect();
                    let face_set: BTreeSet<FaceId> = face_ids.iter().copied().collect();
                    let sharp = find_sharp_edges(&content.mesh, Some(&face_set))?;
                    (BevelTarget::Faces(face_ids), sharp, true)
                } else {
                    return Err(format!(
                        "bevel_edges target {target_name:?} must resolve to edges or faces"
                    )
                    .into());
                }
            }
        };

    if edges.is_empty() {
        return Err("bevel_edges found no sharp interior edges to bevel".into());
    }

    let total_candidate_edges = edges.len();
    let components = connected_edge_components(&content.mesh, &edges);

    // Fast path for a single connected component: probe directly against content.mesh without cloning.
    if components.len() == 1 {
        let comp = &components[0];
        if let Some((op, kernel_op, _next)) =
            try_plan_bevel_component(&content.mesh, comp, width_f32, segments, false)
        {
            let mut extra = Map::new();
            extra.insert("kernel_op".into(), json!(kernel_op));
            extra.insert("beveled_edge_count".into(), json!(comp.len()));
            extra.insert("segments".into(), json!(segments));
            return Ok(CompiledVerb {
                commands: vec![DocumentCommand::Operation {
                    operation: op,
                    output_prefix,
                }],
                extra_metadata: extra,
            });
        }
        if !allow_partial_filter {
            if segments == 1
                && let Some(compiled) = try_plan_planar_cap_chamfers(
                    &content.mesh,
                    &bevel_target,
                    width_f32,
                    output_prefix.as_deref(),
                )
            {
                return Ok(compiled);
            }
            // Preserve the kernel's exact diagnostic for an explicit edge selection.
            let primary = if segments == 1 {
                Operation::ConnectedBevel {
                    edges: comp.clone(),
                    width: width_f32,
                }
            } else {
                Operation::RoundedBevel {
                    edges: comp.clone(),
                    width: width_f32,
                    segments,
                }
            };
            let mut extra = Map::new();
            extra.insert(
                "kernel_op".into(),
                json!(if segments == 1 {
                    "connected_bevel"
                } else {
                    "rounded_bevel"
                }),
            );
            extra.insert("beveled_edge_count".into(), json!(comp.len()));
            extra.insert("segments".into(), json!(segments));
            return Ok(CompiledVerb {
                commands: vec![DocumentCommand::Operation {
                    operation: primary,
                    output_prefix,
                }],
                extra_metadata: extra,
            });
        }
    }

    // Multi-component or partially eligible sharp-edge set (e.g., drilled flanges / holed plates):
    // probe each component in deterministic order against a live working mesh so only valid
    // geometry-preserving bevel ops are emitted.
    let single_component_already_failed = components.len() == 1;
    let mut working = content.mesh.clone();
    let mut planned_ops: Vec<(Operation, &'static str, usize)> = Vec::new();
    let mut unhandled_components: Vec<Vec<EdgeId>> = Vec::new();
    let mut beveled_count = 0usize;

    for (idx, comp) in components.iter().enumerate() {
        let has_more = idx + 1 < components.len();
        let active: Vec<EdgeId> = comp
            .iter()
            .copied()
            .filter(|eid| working.edges.contains_key(eid))
            .collect();
        if active.is_empty() {
            continue;
        }
        if !(single_component_already_failed && idx == 0)
            && let Some((op, name, next_mesh)) =
                try_plan_bevel_component(&working, &active, width_f32, segments, has_more)
        {
            let count = active.len();
            if let Some(next_mesh) = next_mesh {
                working = next_mesh;
            }
            beveled_count += count;
            planned_ops.push((op, name, count));
            continue;
        }
        if !allow_partial_filter {
            continue;
        }
        // Try clean trivalent sub-components first.
        let trivalent = filter_trivalent_edges(&working, &active);
        let mut handled_any = false;
        if !trivalent.is_empty() && trivalent.len() < active.len() {
            let sub_comps = connected_edge_components(&working, &trivalent);
            for (sidx, sub) in sub_comps.iter().enumerate() {
                let need_next = has_more || sidx + 1 < sub_comps.len();
                if let Some((op, name, next_mesh)) =
                    try_plan_bevel_component(&working, sub, width_f32, segments, need_next)
                {
                    let count = sub.len();
                    if let Some(next_mesh) = next_mesh {
                        working = next_mesh;
                    }
                    beveled_count += count;
                    planned_ops.push((op, name, count));
                    handled_any = true;
                }
            }
        }
        if !handled_any {
            unhandled_components.push(active);
        }
    }

    // Before falling back to isolated prismatic edges (which skip short arc chords),
    // try exact planar-cap chamfers for segments == 1 (handles rounded rectangles, circles, arcs, and holed caps).
    if planned_ops.is_empty()
        && segments == 1
        && let Some(compiled) = try_plan_planar_cap_chamfers(
            &content.mesh,
            &bevel_target,
            width_f32,
            output_prefix.as_deref(),
        )
    {
        return Ok(compiled);
    }

    if allow_partial_filter {
        for (uidx, comp) in unhandled_components.iter().enumerate() {
            let has_more = uidx + 1 < unhandled_components.len();
            let active: Vec<EdgeId> = comp
                .iter()
                .copied()
                .filter(|eid| working.edges.contains_key(eid))
                .collect();
            if active.is_empty() {
                continue;
            }
            if let Some((op, name, count, next_mesh)) =
                try_plan_prismatic_subset(&working, &active, width_f32, segments, has_more)
            {
                if let Some(next_mesh) = next_mesh {
                    working = next_mesh;
                }
                beveled_count += count;
                planned_ops.push((op, name, count));
            }
        }
    }

    if planned_ops.is_empty() {
        // Fall back to emitting the primary op on the first component so the kernel returns its exact diagnostic.
        let primary = if segments == 1 {
            Operation::ConnectedBevel {
                edges: components[0].clone(),
                width: width_f32,
            }
        } else {
            Operation::RoundedBevel {
                edges: components[0].clone(),
                width: width_f32,
                segments,
            }
        };
        let mut extra = Map::new();
        extra.insert(
            "kernel_op".into(),
            json!(if segments == 1 {
                "connected_bevel"
            } else {
                "rounded_bevel"
            }),
        );
        extra.insert("beveled_edge_count".into(), json!(components[0].len()));
        extra.insert("segments".into(), json!(segments));
        return Ok(CompiledVerb {
            commands: vec![DocumentCommand::Operation {
                operation: primary,
                output_prefix,
            }],
            extra_metadata: extra,
        });
    }

    let op_count = planned_ops.len();
    let primary_kernel_op = planned_ops[0].1;
    let commands: Vec<DocumentCommand> = planned_ops
        .into_iter()
        .enumerate()
        .map(
            |(idx, (operation, _name, _cnt))| DocumentCommand::Operation {
                operation,
                output_prefix: if op_count == 1 {
                    output_prefix.clone()
                } else {
                    output_prefix.as_ref().map(|p| format!("{p}_{}", idx + 1))
                },
            },
        )
        .collect();

    let mut extra = Map::new();
    extra.insert("kernel_op".into(), json!(primary_kernel_op));
    extra.insert("beveled_edge_count".into(), json!(beveled_count));
    if total_candidate_edges > beveled_count {
        extra.insert(
            "skipped_edge_count".into(),
            json!(total_candidate_edges - beveled_count),
        );
    }
    extra.insert("segments".into(), json!(segments));
    Ok(CompiledVerb {
        commands,
        extra_metadata: extra,
    })
}

fn mesh_triangle_count(mesh: &PolyMesh) -> usize {
    mesh.faces
        .values()
        .map(|f| f.vertices.len().saturating_sub(2))
        .sum()
}

fn aabbs_disjoint(a: ([f64; 3], [f64; 3]), b: ([f64; 3], [f64; 3])) -> bool {
    (0..3).any(|k| a.1[k] < b.0[k] || b.1[k] < a.0[k])
}

fn aabb_union(a: ([f64; 3], [f64; 3]), b: ([f64; 3], [f64; 3])) -> ([f64; 3], [f64; 3]) {
    (
        [a.0[0].min(b.0[0]), a.0[1].min(b.0[1]), a.0[2].min(b.0[2])],
        [a.1[0].max(b.1[0]), a.1[1].max(b.1[1]), a.1[2].max(b.1[2])],
    )
}

fn merge_disjoint_meshes(meshes: &[&PolyMesh]) -> Option<PolyMesh> {
    let total_tris: usize = meshes.iter().map(|m| mesh_triangle_count(m)).sum();
    if total_tris > mesh_model::boolean::MAX_SOURCE_TRIANGLES {
        return None;
    }
    let total_verts: usize = meshes.iter().map(|m| m.vertices.len()).sum();
    let total_faces: usize = meshes.iter().map(|m| m.faces.len()).sum();
    if total_verts > 100_000 || total_faces > 100_000 {
        return None;
    }

    let mut combined = PolyMesh::default();
    let mut next_id = 1u64;
    let mut vmaps: Vec<BTreeMap<VertexId, VertexId>> = Vec::with_capacity(meshes.len());

    // Allocate vertices, then faces, then edges from a single monotonic next_id so
    // topology_ids::valid takes its O(1) disjoint-range fast path.
    for &mesh in meshes {
        let mut vmap = BTreeMap::new();
        for (&old_vid, &pos) in &mesh.vertices {
            let new_vid = VertexId(next_id);
            next_id += 1;
            vmap.insert(old_vid, new_vid);
            combined.vertices.insert(new_vid, pos);
        }
        vmaps.push(vmap);
    }

    for (&mesh, vmap) in meshes.iter().zip(&vmaps) {
        for (&old_fid, face) in &mesh.faces {
            let new_fid = FaceId(next_id);
            next_id += 1;
            let mut cloned = face.clone();
            cloned.vertices = face.vertices.iter().map(|v| vmap[v]).collect();
            combined.faces.insert(new_fid, cloned);
            if let Some(uv1) = mesh.game_attributes.uv1.get(&old_fid) {
                combined.game_attributes.uv1.insert(new_fid, uv1.clone());
            }
            if let Some(colors) = mesh.game_attributes.colors.get(&old_fid) {
                combined
                    .game_attributes
                    .colors
                    .insert(new_fid, colors.clone());
            }
        }
    }

    for (&mesh, vmap) in meshes.iter().zip(&vmaps) {
        for edge in mesh.edges.values() {
            let new_eid = EdgeId(next_id);
            next_id += 1;
            let mut cloned = edge.clone();
            cloned.vertices = [vmap[&edge.vertices[0]], vmap[&edge.vertices[1]]];
            combined.edges.insert(new_eid, cloned);
        }
    }

    combined.next_id = next_id;
    mesh_model::validate(&combined).ok()?;
    Some(combined)
}

struct PendingBooleanChunk {
    indices: Vec<usize>,
    tris: usize,
    aabb: Option<([f64; 3], [f64; 3])>,
    member_aabbs: Vec<([f64; 3], [f64; 3])>,
}

fn pack_disjoint_boolean_chunks(tool_meshes: Vec<PolyMesh>, max_tris: usize) -> Vec<PolyMesh> {
    // Phase 1: Pack tool indices into AABB-disjoint chunks within `max_tris` before any merge/validate.
    let mut pending: Vec<PendingBooleanChunk> = Vec::new();
    for (idx, mesh) in tool_meshes.iter().enumerate() {
        let tris = mesh_triangle_count(mesh);
        let tool_aabb = mesh_aabb(mesh);
        let mut placed = false;
        for chunk in &mut pending {
            if chunk.tris + tris > max_tris {
                continue;
            }
            let aabb_disjoint = match (chunk.aabb, tool_aabb) {
                (Some(ca), Some(ta)) => {
                    aabbs_disjoint(ca, ta)
                        || chunk.member_aabbs.iter().all(|&ma| aabbs_disjoint(ma, ta))
                }
                _ => true,
            };
            if aabb_disjoint {
                chunk.indices.push(idx);
                chunk.tris += tris;
                if let Some(ta) = tool_aabb {
                    chunk.aabb = Some(match chunk.aabb {
                        Some(ca) => aabb_union(ca, ta),
                        None => ta,
                    });
                    chunk.member_aabbs.push(ta);
                }
                placed = true;
                break;
            }
        }
        if !placed {
            pending.push(PendingBooleanChunk {
                indices: vec![idx],
                tris,
                aabb: tool_aabb,
                member_aabbs: tool_aabb.into_iter().collect(),
            });
        }
    }

    // Phase 2: Merge each packed chunk ONCE (falling back to incremental merge only if validation fails).
    let mut slots: Vec<Option<PolyMesh>> = tool_meshes.into_iter().map(Some).collect();
    let mut out: Vec<PolyMesh> = Vec::with_capacity(pending.len());
    for chunk in pending {
        if chunk.indices.len() == 1 {
            if let Some(m) = slots[chunk.indices[0]].take() {
                out.push(m);
            }
            continue;
        }
        let refs: Vec<&PolyMesh> = chunk
            .indices
            .iter()
            .filter_map(|&i| slots[i].as_ref())
            .collect();
        if let Some(merged) = merge_disjoint_meshes(&refs) {
            for &i in &chunk.indices {
                slots[i] = None;
            }
            out.push(merged);
            continue;
        }
        // Fallback: incremental validated merge within this chunk.
        let mut fallback: Vec<PolyMesh> = Vec::new();
        for &i in &chunk.indices {
            let Some(m) = slots[i].take() else {
                continue;
            };
            let mut merged_into = false;
            for existing in &mut fallback {
                if let Some(combined) = merge_disjoint_meshes(&[existing, &m]) {
                    *existing = combined;
                    merged_into = true;
                    break;
                }
            }
            if !merged_into {
                fallback.push(m);
            }
        }
        out.extend(fallback);
    }
    out
}

fn compile_boolean_op(content: &Content, args: &Map<String, Value>) -> Result<CompiledVerb> {
    let op_str = require_str(args, "operation")?;
    let kind = match op_str {
        "union" => BooleanKind::Union,
        "difference" => BooleanKind::Difference,
        "intersection" => BooleanKind::Intersection,
        other => {
            return Err(format!(
                "invalid boolean_op operation {other:?}; expected union, difference, or intersection"
            )
            .into());
        }
    };

    let tool_opt = args.get("tool").filter(|v| !v.is_null());
    let tools_opt = args.get("tools").filter(|v| !v.is_null());
    if tool_opt.is_some() == tools_opt.is_some() {
        return Err("boolean_op requires exactly one of 'tool' or 'tools'".into());
    }

    let mut tool_meshes = Vec::new();
    let mut single_tool_kind: Option<String> = None;

    if let Some(tool_val) = tool_opt {
        let tool_obj = tool_val
            .as_object()
            .ok_or("boolean_op 'tool' must be an object")?;
        single_tool_kind = Some(require_str(tool_obj, "kind")?.to_owned());
        tool_meshes.push(build_boolean_tool_mesh(tool_obj)?);
    } else if let Some(tools_val) = tools_opt {
        let arr = tools_val
            .as_array()
            .ok_or("boolean_op 'tools' must be an array of 1..=32 tool objects")?;
        if arr.is_empty() || arr.len() > MAX_BATCHED_BOOLEAN_TOOLS {
            return Err(format!(
                "boolean_op 'tools' requires 1..={MAX_BATCHED_BOOLEAN_TOOLS} primitives (got {})",
                arr.len()
            )
            .into());
        }
        tool_meshes.reserve(arr.len());
        for (idx, item) in arr.iter().enumerate() {
            let tool_obj = item
                .as_object()
                .ok_or_else(|| format!("boolean_op tools[{idx}] must be an object"))?;
            if arr.len() == 1 {
                single_tool_kind = Some(require_str(tool_obj, "kind")?.to_owned());
            }
            tool_meshes.push(build_boolean_tool_mesh(tool_obj)?);
        }
    }

    let tool_count = tool_meshes.len();
    let output_prefix = optional_str(args, "output_prefix")?.map(str::to_owned);
    let (boolean_commands, batched_single_pass) = if tool_count == 1 {
        let operand = tool_meshes.into_iter().next().unwrap();
        mesh_model::spatial::remember_validated_mesh(&operand);
        (
            vec![DocumentCommand::Operation {
                operation: Operation::BooleanSolid {
                    kind,
                    operand: Box::new(operand),
                    operand_roles: BTreeMap::new(),
                },
                output_prefix,
            }],
            false,
        )
    } else if let Some(combined) = {
        let refs: Vec<&PolyMesh> = tool_meshes.iter().collect();
        merge_disjoint_meshes(&refs)
    } {
        mesh_model::spatial::remember_validated_mesh(&combined);
        (
            vec![DocumentCommand::Operation {
                operation: Operation::BooleanSolid {
                    kind,
                    operand: Box::new(combined),
                    operand_roles: BTreeMap::new(),
                },
                output_prefix,
            }],
            true,
        )
    } else {
        // Bounded disjoint chunking: pack disjoint tools into validated chunks up to
        // MAX_BOOLEAN_CHUNK_TRIANGLES so large or partially overlapping batches run in
        // minimal passes instead of falling all the way back to 1-by-1 Booleans.
        let chunks = pack_disjoint_boolean_chunks(tool_meshes, MAX_BOOLEAN_CHUNK_TRIANGLES);
        let chunk_count = chunks.len();
        let cmds = chunks
            .into_iter()
            .enumerate()
            .map(|(idx, mesh)| {
                mesh_model::spatial::remember_validated_mesh(&mesh);
                DocumentCommand::Operation {
                    operation: Operation::BooleanSolid {
                        kind,
                        operand: Box::new(mesh),
                        operand_roles: BTreeMap::new(),
                    },
                    output_prefix: if chunk_count == 1 {
                        output_prefix.clone()
                    } else {
                        output_prefix.as_ref().map(|p| format!("{p}_{}", idx + 1))
                    },
                }
            })
            .collect();
        (cmds, chunk_count == 1)
    };

    // Automatically convert declared quad surfaces (e.g. from loft_sections / revolve_profile / sweep_profile)
    // into ordinary planar triangles before BooleanSolid inside the same atomic transaction.
    let quad_faces: Vec<FaceId> = content
        .mesh
        .faces
        .iter()
        .filter_map(|(&fid, face)| face.quad_diagonal.is_some().then_some(fid))
        .collect();
    let triangulated_quad_count = quad_faces.len();
    let boolean_pass_count = boolean_commands.len();

    let mut commands = Vec::with_capacity(
        triangulated_quad_count.div_ceil(MAX_TRIANGULATE_FACES_BATCH) + boolean_pass_count,
    );
    for chunk in quad_faces.chunks(MAX_TRIANGULATE_FACES_BATCH) {
        commands.push(DocumentCommand::Operation {
            operation: Operation::TriangulateFaces {
                faces: chunk.to_vec(),
            },
            output_prefix: None,
        });
    }
    commands.extend(boolean_commands);

    let mut extra = Map::new();
    extra.insert("operation".into(), json!(op_str));
    if let Some(tk) = single_tool_kind {
        extra.insert("tool_kind".into(), json!(tk));
    }
    extra.insert("tool_count".into(), json!(tool_count));
    extra.insert("batched_single_pass".into(), json!(batched_single_pass));
    extra.insert("boolean_passes".into(), json!(boolean_pass_count));
    if triangulated_quad_count > 0 {
        extra.insert("auto_triangulated_quads".into(), json!(true));
        extra.insert(
            "triangulated_quad_count".into(),
            json!(triangulated_quad_count),
        );
    }
    Ok(CompiledVerb {
        commands,
        extra_metadata: extra,
    })
}

fn compile_sketch_extrude(args: &Map<String, Value>) -> Result<CompiledVerb> {
    let outer_obj = args
        .get("outer")
        .and_then(Value::as_object)
        .ok_or("sketch_extrude requires an 'outer' profile object")?;
    let outer = parse_profile_shape(outer_obj)?;

    let mut holes = Vec::new();
    if let Some(holes_val) = args.get("holes")
        && !holes_val.is_null()
    {
        let arr = holes_val
            .as_array()
            .ok_or("sketch_extrude 'holes' must be an array")?;
        for (idx, item) in arr.iter().enumerate() {
            let hobj = item
                .as_object()
                .ok_or_else(|| format!("holes[{idx}] must be an object"))?;
            let name = require_str(hobj, "name")?.to_owned();
            let shape = if let Some(shape_obj) = hobj.get("shape").and_then(Value::as_object) {
                parse_profile_shape(shape_obj)?
            } else {
                parse_profile_shape(hobj)?
            };
            holes.push(mesh_model::ProfileHole { name, shape });
        }
    }

    let height = require_f64(args, "height")?;
    if height <= 0.0 {
        return Err("sketch_extrude 'height' must be positive".into());
    }
    let height_f32 = height as f32;
    if !height_f32.is_finite() || height_f32 <= 0.0 {
        return Err("sketch_extrude 'height' must be finite positive f32".into());
    }

    let plane_origin = optional_vec3_f64(args, "plane_origin")?.unwrap_or([0.0, 0.0, 0.0]);
    let plane_normal = optional_vec3_f64(args, "plane_normal")?.unwrap_or([0.0, 0.0, 1.0]);
    let unit_normal = normalize_f64(plane_normal, "plane_normal")?;
    let needs_plane_transform = plane_origin.iter().any(|&x| x != 0.0)
        || (unit_normal[0].abs() > 1e-12
            || unit_normal[1].abs() > 1e-12
            || (unit_normal[2] - 1.0).abs() > 1e-12);

    let output_prefix = optional_str(args, "output_prefix")?.map(str::to_owned);
    let profile_prefix = match &output_prefix {
        Some(p) => format!("{p}_profile"),
        None => "_sketch_profile".to_owned(),
    };
    let profile = mesh_model::Profile { outer, holes };

    let mut commands = vec![DocumentCommand::Operation {
        operation: Operation::AppendProfile { profile },
        output_prefix: Some(profile_prefix.clone()),
    }];

    let profile_faces_ref = format!("${profile_prefix}.faces");
    if needs_plane_transform {
        let rot = z_to_normal_matrix_f64(unit_normal)?;
        let matrix = to_f32_mat3(rot)?;
        let offset = to_f32_vec3(plane_origin, "plane_origin")?;
        commands.push(DocumentCommand::ApplyToTarget {
            target: Target {
                source: Source::Vertices {
                    target: Box::new(Target {
                        source: Source::Named {
                            name: profile_faces_ref.clone(),
                        },
                        entity_kind: EntityKind::Face,
                        min_count: 1,
                        max_count: 1,
                    }),
                },
                entity_kind: EntityKind::Vertex,
                min_count: 3,
                max_count: 100_000,
            },
            operation: SelectionOperation::Transform { matrix, offset },
            output_prefix: None,
        });
    }

    commands.push(DocumentCommand::ApplyToSelection {
        name: profile_faces_ref,
        operation: SelectionOperation::ExtrudeProfile { height: height_f32 },
        output_prefix,
    });

    Ok(CompiledVerb {
        commands,
        extra_metadata: Map::new(),
    })
}

fn resolve_target_vertices(content: &Content, target: Option<&str>) -> Result<Vec<VertexId>> {
    match target {
        None | Some("all") | Some("$all") => {
            if content.mesh.vertices.is_empty() {
                return Err("mesh has no vertices to transform".into());
            }
            Ok(content.mesh.vertices.keys().copied().collect())
        }
        Some(name) => {
            let entities = resolve_named_entities(content, name)?;
            let mut verts = BTreeSet::new();
            for entity in entities {
                match entity {
                    EntityRef::Vertex(v) => {
                        verts.insert(v);
                    }
                    EntityRef::Edge(e) => {
                        if let Some(edge) = content.mesh.edges.get(&e) {
                            verts.extend(edge.vertices);
                        }
                    }
                    EntityRef::Face(f) => {
                        if let Some(face) = content.mesh.faces.get(&f) {
                            verts.extend(face.vertices.iter().copied());
                        }
                    }
                }
            }
            if verts.is_empty() {
                return Err(format!("target {name:?} resolved no vertices").into());
            }
            Ok(verts.into_iter().collect())
        }
    }
}

fn resolve_target_faces(content: &Content, target: Option<&str>) -> Result<Vec<FaceId>> {
    match target {
        None | Some("all") | Some("$all") => {
            if content.mesh.faces.is_empty() {
                return Err("mesh has no faces".into());
            }
            Ok(content.mesh.faces.keys().copied().collect())
        }
        Some(name) => {
            let tref = ensure_dollar(name)?;
            Ok(content.resolve_faces(&tref)?)
        }
    }
}

fn compile_transform_or_pattern(
    content: &Content,
    args: &Map<String, Value>,
) -> Result<CompiledVerb> {
    let mode = require_str(args, "mode")?;
    let target = optional_str(args, "target")?;
    let output_prefix = optional_str(args, "output_prefix")?.map(str::to_owned);

    let operation = match mode {
        "translate" => {
            let offset = optional_vec3_f64(args, "offset")?
                .ok_or("transform_or_pattern(mode='translate') requires 'offset'")?;
            let vertices = resolve_target_vertices(content, target)?;
            Operation::Transform {
                vertices,
                matrix: IDENTITY_F32,
                offset: to_f32_vec3(offset, "translate offset")?,
            }
        }
        "rotate" => {
            let angle_deg = require_f64(args, "angle_deg")?;
            let axis = optional_vec3_f64(args, "axis")?.unwrap_or([0.0, 0.0, 1.0]);
            let origin = optional_vec3_f64(args, "origin")?.unwrap_or([0.0, 0.0, 0.0]);
            let rot = axis_angle_matrix_f64(axis, angle_deg)?;
            let rotated_origin = mat_mul_vec3(&rot, origin);
            let offset = [
                origin[0] - rotated_origin[0],
                origin[1] - rotated_origin[1],
                origin[2] - rotated_origin[2],
            ];
            let vertices = resolve_target_vertices(content, target)?;
            Operation::Transform {
                vertices,
                matrix: to_f32_mat3(rot)?,
                offset: to_f32_vec3(offset, "rotate offset")?,
            }
        }
        "scale" => {
            let scale_val = args
                .get("scale")
                .ok_or("transform_or_pattern(mode='scale') requires 'scale'")?;
            let factors: [f64; 3] = if let Some(s) = scale_val.as_f64() {
                [s, s, s]
            } else {
                serde_json::from_value(scale_val.clone())
                    .map_err(|e| format!("field \"scale\" must be a number or [sx, sy, sz]: {e}"))?
            };
            if factors.iter().any(|&s| !s.is_finite() || s <= 0.0) {
                return Err("scale factors must be finite and positive".into());
            }
            let origin = optional_vec3_f64(args, "origin")?.unwrap_or([0.0, 0.0, 0.0]);
            let mat = [
                [factors[0], 0.0, 0.0],
                [0.0, factors[1], 0.0],
                [0.0, 0.0, factors[2]],
            ];
            let offset = [
                origin[0] * (1.0 - factors[0]),
                origin[1] * (1.0 - factors[1]),
                origin[2] * (1.0 - factors[2]),
            ];
            let vertices = resolve_target_vertices(content, target)?;
            Operation::Transform {
                vertices,
                matrix: to_f32_mat3(mat)?,
                offset: to_f32_vec3(offset, "scale offset")?,
            }
        }
        "mirror" => {
            let plane_normal = match optional_vec3_f64(args, "plane_normal")? {
                Some(n) => n,
                None => optional_vec3_f64(args, "axis")?.ok_or(
                    "transform_or_pattern(mode='mirror') requires 'plane_normal' (or 'axis')",
                )?,
            };
            let origin = optional_vec3_f64(args, "origin")?.unwrap_or([0.0, 0.0, 0.0]);
            let keep_original = optional_bool(args, "keep_original", true)?;
            let faces = resolve_target_faces(content, target)?;
            Operation::Mirror {
                faces,
                origin: to_f32_vec3(origin, "mirror origin")?,
                normal: to_f32_vec3(plane_normal, "mirror plane_normal")?,
                keep_original,
            }
        }
        "linear_array" => {
            let count = optional_u32(args, "count")?
                .ok_or("transform_or_pattern(mode='linear_array') requires 'count'")?;
            let spacing = match optional_vec3_f64(args, "spacing")? {
                Some(s) => s,
                None => optional_vec3_f64(args, "offset")?.ok_or(
                    "transform_or_pattern(mode='linear_array') requires 'spacing' (or 'offset')",
                )?,
            };
            let faces = resolve_target_faces(content, target)?;
            Operation::LinearArray {
                faces,
                offset: to_f32_vec3(spacing, "linear_array spacing")?,
                count,
            }
        }
        "radial_array" => {
            let count = optional_u32(args, "count")?
                .ok_or("transform_or_pattern(mode='radial_array') requires 'count'")?;
            if count == 0 {
                return Err("radial_array 'count' must be at least 1".into());
            }
            let axis = optional_vec3_f64(args, "axis")?.unwrap_or([0.0, 0.0, 1.0]);
            let origin = optional_vec3_f64(args, "origin")?.unwrap_or([0.0, 0.0, 0.0]);
            let step_degrees = optional_f64(args, "angle_deg")?.unwrap_or(360.0 / f64::from(count));
            let faces = resolve_target_faces(content, target)?;
            Operation::RadialArray {
                faces,
                axis_origin: to_f32_vec3(origin, "radial_array origin")?,
                axis_direction: to_f32_vec3(axis, "radial_array axis")?,
                step_degrees: step_degrees as f32,
                count,
            }
        }
        "mirror_weld" => {
            let opts = parse_mirror_weld_options(args)?;
            let report = mesh_model::game::mirror_weld_mesh(&content.mesh, &opts)?;
            let mut extra = Map::new();
            extra.insert("status".into(), json!("ok"));
            extra.insert("mode".into(), json!("mirror_weld"));
            extra.insert("source_faces".into(), json!(report.source_faces));
            extra.insert("mirrored_faces".into(), json!(report.mirrored_faces));
            extra.insert(
                "welded_center_vertices".into(),
                json!(report.welded_center_vertices),
            );
            extra.insert("closed_manifold".into(), json!(report.closed_manifold));
            return Ok(CompiledVerb {
                commands: vec![DocumentCommand::Operation {
                    operation: Operation::Game(mesh_model::game::GameOperation::LoadMesh {
                        mesh: Box::new(report.mesh),
                        replace: true,
                        allow_self_intersections: false,
                    }),
                    output_prefix,
                }],
                extra_metadata: extra,
            });
        }
        other => {
            return Err(format!(
                "invalid transform_or_pattern mode {other:?}; expected translate, rotate, scale, mirror, mirror_weld, linear_array, or radial_array"
            )
            .into());
        }
    };

    let mut extra = Map::new();
    extra.insert("mode".into(), json!(mode));
    Ok(CompiledVerb {
        commands: vec![DocumentCommand::Operation {
            operation,
            output_prefix,
        }],
        extra_metadata: extra,
    })
}

fn compile_subdivide_or_smooth(
    content: &Content,
    args: &Map<String, Value>,
) -> Result<CompiledVerb> {
    let levels = optional_u32(args, "levels")?.unwrap_or(1);
    if !(1..=4).contains(&levels) {
        return Err("subdivide_or_smooth 'levels' must be in 1..=4".into());
    }
    let target = optional_str(args, "target")?;
    let output_prefix = optional_str(args, "output_prefix")?.map(str::to_owned);

    let commands = if levels > 1 {
        let resolved = match target {
            None | Some("all") | Some("$all") => Some(resolve_target_faces(content, None)?),
            Some(name) => match resolve_target_faces(content, Some(name)) {
                Ok(faces) if !faces.is_empty() => Some(faces),
                _ => None,
            },
        };
        if let Some(faces) = resolved {
            vec![DocumentCommand::Operation {
                operation: Operation::Game(mesh_model::game::GameOperation::Edit {
                    faces,
                    edit: mesh_model::game::Edit::SubdivideLevels { levels },
                }),
                output_prefix,
            }]
        } else {
            let base_prefix = output_prefix.as_deref().unwrap_or("_subdiv");
            let mut cmds = Vec::with_capacity(levels as usize);
            let mut prev_prefix = String::new();
            let sel_name = ensure_dollar(target.unwrap_or("all"))?;
            for level in 0..levels {
                let is_last = level + 1 == levels;
                let pass_prefix = if is_last {
                    output_prefix.clone()
                } else {
                    Some(format!("{base_prefix}_l{}", level + 1))
                };
                let name = if level == 0 {
                    sel_name.clone()
                } else {
                    format!("${prev_prefix}.faces")
                };
                cmds.push(DocumentCommand::ApplyToSelection {
                    name,
                    operation: SelectionOperation::Subdivide {},
                    output_prefix: pass_prefix.clone(),
                });
                if let Some(p) = pass_prefix {
                    prev_prefix = p;
                }
            }
            cmds
        }
    } else {
        let cmd = match target {
            None | Some("all") | Some("$all") => {
                let faces = resolve_target_faces(content, None)?;
                DocumentCommand::Operation {
                    operation: Operation::Subdivide { faces },
                    output_prefix,
                }
            }
            Some(name) => DocumentCommand::ApplyToSelection {
                name: ensure_dollar(name)?,
                operation: SelectionOperation::Subdivide {},
                output_prefix,
            },
        };
        vec![cmd]
    };

    let mut extra = Map::new();
    extra.insert("levels".into(), json!(levels));
    Ok(CompiledVerb {
        commands,
        extra_metadata: extra,
    })
}

/// Shared flat-verb compiler used by the 32 top-level MCP modeling verbs and `explore_variants` `steps`.
pub(crate) fn compile_verb(
    content: &Content,
    verb: &str,
    args: &Map<String, Value>,
) -> Result<CompiledVerb> {
    match verb {
        "select_geometry" => compile_select_geometry(args),
        "extrude_faces" => compile_extrude_faces(content, args),
        "inset_faces" => compile_inset_faces(content, args),
        "bevel_edges" => compile_bevel_edges(content, args),
        "boolean_op" => compile_boolean_op(content, args),
        "sketch_extrude" => compile_sketch_extrude(args),
        "transform_or_pattern" => compile_transform_or_pattern(content, args),
        "subdivide_or_smooth" => compile_subdivide_or_smooth(content, args),
        other if cad::is_cad_tool(other) => cad::compile_cad_verb(content, other, args),
        other if game::is_compiled_game_verb(other) => {
            game::compile_game_verb(content, other, args)
        }
        other if sculpt::is_sculpt_tool(other) => sculpt::compile_sculpt_verb(content, other, args),
        other if world::is_world_tool(other) => world::compile_world_verb(content, other, args),
        other => Err(format!("unknown modeling verb {other:?}").into()),
    }
}

fn require_ordinary_mode(session: &Session, tool: &str) -> Result<()> {
    if session.session_mode() != "ordinary" {
        return Err(format!(
            "{tool} requires ordinary session mode (currently {})",
            session.session_mode()
        )
        .into());
    }
    Ok(())
}

fn tool_select_geometry(session: &mut Session, args: &Map<String, Value>) -> Result<ToolSuccess> {
    require_ordinary_mode(session, "select_geometry")?;
    let raw_name = require_str(args, "name")?;
    let clean_name = strip_dollar(raw_name);
    if clean_name.is_empty() {
        return Err("select_geometry requires a non-empty 'name'".into());
    }
    let normal = parse_vec3_f64(args, "normal")?;
    let min_dot = optional_f64(args, "min_dot")?.unwrap_or(0.99);
    let expected_revision =
        optional_u64(args, "expected_revision")?.unwrap_or_else(|| session.active_revision());
    let request_id = optional_str(args, "request_id")?
        .map(str::to_owned)
        .unwrap_or_else(|| session.next_mcp_request_id("select"));

    session.execute(Request::SelectNormal {
        request_id,
        expected_revision,
        name: clean_name.to_owned(),
        normal,
        min_dot,
    })?;

    let dollar_name = format!("${clean_name}");
    let (matched_count, entity_kind) = match session.document.resolve_selection(&dollar_name) {
        Ok(refs) => {
            let kind = match refs.first().map(|r| r.entity) {
                Some(EntityRef::Edge(_)) => "edge",
                Some(EntityRef::Vertex(_)) => "vertex",
                _ => "face",
            };
            (refs.len(), kind)
        }
        Err(_) => {
            let count = session
                .document
                .selection(clean_name)
                .map_or(0, |s| s.entities.len());
            (count, "face")
        }
    };

    Ok(ToolSuccess::Json(json!({
        "name": clean_name,
        "matched_count": matched_count,
        "entity_kind": entity_kind,
        "revision": session.document.revision(),
        "document_id": session.document.id(),
    })))
}

fn execute_compiled_verb(
    session: &mut Session,
    tool: &str,
    args: &Map<String, Value>,
) -> Result<ToolSuccess> {
    require_ordinary_mode(session, tool)?;
    let prepare_only = optional_bool(args, "prepare_only", false)?;
    let detail = match optional_str(args, "detail")? {
        None | Some("compact") => ResponseDetail::Compact,
        Some("full") => ResponseDetail::Full,
        Some(other) => {
            return Err(
                format!("invalid detail {other:?}; expected \"compact\" or \"full\"").into(),
            );
        }
    };
    let expected_revision =
        optional_u64(args, "expected_revision")?.unwrap_or_else(|| session.active_revision());
    session.guard(expected_revision)?;
    let request_id = optional_str(args, "request_id")?
        .map(str::to_owned)
        .unwrap_or_else(|| session.next_mcp_request_id(tool));

    mesh_model::spatial::with_intersection_audit_reuse(|| {
        mesh_model::spatial::remember_validated_mesh(session.document.mesh());
        let compiled = compile_verb(session.document.content(), tool, args)?;
        let req = if prepare_only {
            Request::Prepare {
                detail,
                request_id,
                expected_revision,
                commands: compiled.commands,
            }
        } else {
            Request::Apply {
                detail,
                request_id,
                expected_revision,
                commands: compiled.commands,
            }
        };

        let mut res = session
            .execute(req)
            .map_err(crate::mcp::tools::sanitize_mcp_error)?;
        if let Some(obj) = res.as_object_mut() {
            for (k, v) in compiled.extra_metadata {
                obj.entry(k).or_insert(v);
            }
        }
        Ok(ToolSuccess::Json(res))
    })
}

fn parse_mirror_weld_axis(args: &Map<String, Value>) -> Result<mesh_model::game::MirrorAxis> {
    match args.get("axis") {
        None | Some(Value::Null) => Ok(mesh_model::game::MirrorAxis::X),
        Some(Value::String(s)) => match s.trim().to_ascii_lowercase().as_str() {
            "x" => Ok(mesh_model::game::MirrorAxis::X),
            "y" => Ok(mesh_model::game::MirrorAxis::Y),
            "z" => Ok(mesh_model::game::MirrorAxis::Z),
            other => Err(format!(
                "invalid mirror_weld axis {other:?}; expected \"x\", \"y\", or \"z\""
            )
            .into()),
        },
        Some(v) => {
            let arr: [f64; 3] = serde_json::from_value(v.clone()).map_err(|e| {
                format!("field \"axis\" for mode='mirror_weld' must be \"x\"|\"y\"|\"z\" or [x, y, z]: {e}")
            })?;
            let unit = normalize_f64(arr, "mirror_weld axis")?;
            let ax = unit[0].abs();
            let ay = unit[1].abs();
            let az = unit[2].abs();
            if ax >= ay && ax >= az {
                Ok(mesh_model::game::MirrorAxis::X)
            } else if ay >= ax && ay >= az {
                Ok(mesh_model::game::MirrorAxis::Y)
            } else {
                Ok(mesh_model::game::MirrorAxis::Z)
            }
        }
    }
}

fn parse_mirror_weld_options(
    args: &Map<String, Value>,
) -> Result<mesh_model::game::MirrorWeldOptions> {
    let axis = parse_mirror_weld_axis(args)?;
    let keep_positive = optional_bool(args, "keep_positive", true)?;
    let clip_center = optional_bool(args, "clip_center", true)?;
    let weld_tolerance_f64 = optional_f64(args, "weld_tolerance")?.unwrap_or(1e-3);
    if !weld_tolerance_f64.is_finite() || weld_tolerance_f64 < 0.0 {
        return Err(format!(
            "transform_or_pattern(mode='mirror_weld') 'weld_tolerance' must be finite and >= 0 (got {weld_tolerance_f64})"
        )
        .into());
    }
    let weld_tolerance = weld_tolerance_f64 as f32;
    if !weld_tolerance.is_finite() || weld_tolerance < 0.0 {
        return Err(
            "transform_or_pattern(mode='mirror_weld') 'weld_tolerance' exceeds finite f32 range"
                .into(),
        );
    }
    let offset_mirrored_uv = optional_bool(args, "offset_mirrored_uv", false)?;
    Ok(mesh_model::game::MirrorWeldOptions {
        axis,
        keep_positive,
        clip_center,
        weld_tolerance,
        offset_mirrored_uv,
    })
}

fn tool_mirror_weld(session: &mut Session, args: &Map<String, Value>) -> Result<ToolSuccess> {
    require_ordinary_mode(session, "transform_or_pattern")?;
    let prepare_only = optional_bool(args, "prepare_only", false)?;
    let detail = match optional_str(args, "detail")? {
        None | Some("compact") => ResponseDetail::Compact,
        Some("full") => ResponseDetail::Full,
        Some(other) => {
            return Err(
                format!("invalid detail {other:?}; expected \"compact\" or \"full\"").into(),
            );
        }
    };
    let expected_revision =
        optional_u64(args, "expected_revision")?.unwrap_or_else(|| session.active_revision());
    session.guard(expected_revision)?;
    let request_id = optional_str(args, "request_id")?
        .map(str::to_owned)
        .unwrap_or_else(|| session.next_mcp_request_id("mirror_weld"));
    let output_prefix = optional_str(args, "output_prefix")?.map(str::to_owned);

    let opts = parse_mirror_weld_options(args)?;
    let report = mesh_model::game::mirror_weld_mesh(session.document.mesh(), &opts)?;
    let source_faces = report.source_faces;
    let mirrored_faces = report.mirrored_faces;
    let welded_center_vertices = report.welded_center_vertices;
    let closed_manifold = report.closed_manifold;

    let commands = vec![DocumentCommand::Operation {
        operation: Operation::Game(mesh_model::game::GameOperation::LoadMesh {
            mesh: Box::new(report.mesh),
            replace: true,
            allow_self_intersections: false,
        }),
        output_prefix,
    }];
    let before_rev = session.document.revision();
    let req = if prepare_only {
        Request::Prepare {
            detail,
            request_id,
            expected_revision,
            commands,
        }
    } else {
        Request::Apply {
            detail,
            request_id,
            expected_revision,
            commands,
        }
    };
    let res = session
        .execute(req)
        .map_err(crate::mcp::tools::sanitize_mcp_error)?;

    let after_rev = session.document.revision();
    if !prepare_only && after_rev != before_rev {
        session.lods.clear();
        session.colliders.clear();
        session.character_skin = None;
    }

    let mut payload = json!({
        "status": "ok",
        "mode": "mirror_weld",
        "source_faces": source_faces,
        "mirrored_faces": mirrored_faces,
        "welded_center_vertices": welded_center_vertices,
        "closed_manifold": closed_manifold,
        "revision": after_rev,
        "document_id": session.document.id(),
    });
    if let (Some(token), Some(obj)) = (res.get("token").cloned(), payload.as_object_mut()) {
        obj.insert("token".into(), token);
    }
    Ok(ToolSuccess::Json(payload))
}

#[inline(never)]
pub(crate) fn call(
    session: &mut Session,
    name: &str,
    args: &Map<String, Value>,
) -> Result<ToolSuccess> {
    if name == "transform_or_pattern" && optional_str(args, "mode")? == Some("mirror_weld") {
        return tool_mirror_weld(session, args);
    }
    match name {
        "select_geometry" => tool_select_geometry(session, args),
        "extrude_faces"
        | "inset_faces"
        | "bevel_edges"
        | "boolean_op"
        | "sketch_extrude"
        | "transform_or_pattern"
        | "subdivide_or_smooth" => execute_compiled_verb(session, name, args),
        other if assembly_verb::is_assembly_tool(other) => {
            assembly_verb::call_assembly_tool(session, other, args)
        }
        other if cad::is_cad_tool(other) => execute_compiled_verb(session, other, args),
        other if game::is_game_tool(other) => game::call_game_tool(session, other, args),
        other if import_verbs::is_import_tool(other) => {
            import_verbs::call_import_tool(session, other, args)
        }
        other if rig_verb::is_rig_tool(other) => rig_verb::call_rig_tool(session, other, args),
        other if character_verb::is_character_tool(other) => {
            character_verb::call_character_tool(session, other, args)
        }
        other if scene_verb::is_scene_tool(other) => {
            scene_verb::call_scene_tool(session, other, args)
        }
        other if sculpt::is_sculpt_tool(other) => execute_compiled_verb(session, other, args),
        other if synth_verb::is_synth_tool(other) => {
            synth_verb::call_synth_tool(session, other, args)
        }
        other if world::is_world_tool(other) => world::call_world_tool(session, other, args),
        other => Err(format!("unknown modeling tool {other:?}").into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotated_boolean_tool_primitives_triangulate_and_subtract_cleanly() {
        let (_, base_box) = mesh_model::plan_and_evaluate(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box {
                size: [4.0, 4.0, 4.0],
            }),
        )
        .unwrap();

        let tools = [
            json!({
                "kind": "cylinder",
                "radius": 0.45,
                "height": 6.0,
                "segments": 24,
                "center": [0.25, -0.15, 0.1],
                "rotation_deg": [37.0, 23.0, 14.0]
            }),
            json!({
                "kind": "cone",
                "radius": 0.55,
                "height": 5.0,
                "segments": 24,
                "center": [-0.3, 0.2, 0.0],
                "rotation_deg": [45.0, 30.0, 15.0]
            }),
            json!({
                "kind": "sphere",
                "radius": 0.65,
                "segments": 12,
                "rings": 8,
                "center": [1.8, 0.0, 0.0],
                "rotation_deg": [25.0, 60.0, 10.0]
            }),
            json!({
                "kind": "box",
                "size": [1.2, 1.2, 5.0],
                "center": [0.0, 0.3, 0.0],
                "rotation_deg": [30.0, 45.0, 60.0]
            }),
        ];

        for tool_val in tools {
            let tool_map = tool_val.as_object().unwrap();
            let operand = build_boolean_tool_mesh(tool_map).expect("rotated tool builds cleanly");
            let (_, result) = mesh_model::plan_and_evaluate(
                &base_box,
                &Operation::BooleanSolid {
                    kind: BooleanKind::Difference,
                    operand: Box::new(operand),
                    operand_roles: BTreeMap::new(),
                },
            )
            .unwrap_or_else(|e| panic!("rotated boolean difference failed for {tool_val}: {e}"));
            assert!(result.faces.len() > base_box.faces.len());
        }

        // Also verify Blind H2H #4's exact angled cylinder union case.
        let (_, housing) = mesh_model::plan_and_evaluate(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box {
                size: [2.0, 2.0, 1.5],
            }),
        )
        .unwrap();
        let angled_arm = json!({
            "kind": "cylinder",
            "radius": 0.25,
            "height": 1.6,
            "segments": 16,
            "center": [0.9, 0.0, 0.3],
            "rotation_deg": [0.0, 22.0, 0.0]
        });
        let arm_operand =
            build_boolean_tool_mesh(angled_arm.as_object().unwrap()).expect("angled arm builds");
        let (_, united) = mesh_model::plan_and_evaluate(
            &housing,
            &Operation::BooleanSolid {
                kind: BooleanKind::Union,
                operand: Box::new(arm_operand),
                operand_roles: BTreeMap::new(),
            },
        )
        .expect("rotated cylinder union must succeed with zero self-intersections");
        assert!(united.faces.len() > housing.faces.len());
    }
}
