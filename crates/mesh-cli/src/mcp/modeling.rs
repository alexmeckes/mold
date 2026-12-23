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
    BooleanKind, EdgeId, FaceId, Operation, PolyMesh, Primitive, RegionAttributePolicy, VertexId,
    bevel_planner::{
        BevelTarget, filter_trivalent_edges, try_plan_bevel_component,
        try_plan_planar_cap_chamfers as plan_planar_cap_chamfers, try_plan_prismatic_subset,
    },
};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet};

#[path = "modeling_assembly.rs"]
mod assembly_verb;
#[path = "modeling_cad.rs"]
mod cad;
#[path = "modeling_game.rs"]
mod game;
#[path = "modeling_import.rs"]
mod import_verbs;
#[path = "modeling_rig.rs"]
mod rig_verb;
pub(super) use rig_verb::with_validated_session_mesh;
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
            "Chamfer (segments=1) or round-bevel (segments>1) sharp edges from a named edge/face selection or all sharp edges of the current mesh. Automatically falls back to exact planar-cap chamfers on rounded-rectangle, circular, and tessellated-arc perimeters; set auto_clamp=true to safely clamp oversized bevel widths and fall back to general-topology beveling on valence-4+, holed, or Boolean seam edges.",
            json!({
                "type": "object",
                "properties": {
                    "target": { "type": "string", "description": "Edge or face selection/output name (e.g. '$top', '$body.edges.top_outer', '$body.faces'), or 'all' (default: all sharp edges of the mesh)." },
                    "width": { "type": "number", "exclusiveMinimum": 0.0, "description": "Positive bevel width." },
                    "segments": { "type": "integer", "minimum": 1, "maximum": 16, "default": 1, "description": "1 = flat chamfer (connected_bevel or planar_cap_chamfer); 2..=16 = rounded_bevel." },
                    "auto_clamp": { "type": "boolean", "default": false, "description": "Safely clamp oversized bevel widths and enable general-topology bevel fallback for valence-4+, holed, or Boolean seam edges (default false)." },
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
                    "seam_fillet_width": {
                        "type": "number",
                        "exclusiveMinimum": 0.0,
                        "description": "Optional positive bevel/fillet width automatically applied to exact non-coplanar Boolean intersection seam edges (with geometric auto-clamping)."
                    },
                    "seam_fillet_segments": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": 16,
                        "default": 2,
                        "description": "Segment count for Boolean-seam auto-filleting (1 = flat chamfer, 2..=16 = rounded fillet; default 2)."
                    },
                    "seam_fillet_profile": {
                        "type": "number",
                        "minimum": 0.0,
                        "maximum": 1.0,
                        "default": 0.5,
                        "description": "Cross-section profile tension for Boolean-seam auto-filleting: 0.0 = concave cove, 0.5 = circular fillet (default), 1.0 = sharp/chamfered ridge."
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

fn compile_planar_cap_chamfers(
    mesh: &PolyMesh,
    target: &BevelTarget,
    width: f32,
    output_prefix: Option<&str>,
) -> Option<CompiledVerb> {
    let planned = plan_planar_cap_chamfers(mesh, target, width)?;
    let chamfered_caps = planned.len();
    let mut commands = Vec::with_capacity(chamfered_caps * 2);
    let mut inset_roles = Vec::with_capacity(chamfered_caps);
    let mut beveled_edge_count = 0usize;

    for (idx, cap) in planned.into_iter().enumerate() {
        let cap_prefix = match (output_prefix, chamfered_caps) {
            (Some(p), 1) => p.to_owned(),
            (Some(p), _) => format!("{p}_cap{}", idx + 1),
            (None, _) => format!("_chamfer_cap{}", idx + 1),
        };
        inset_roles.push(format!("{cap_prefix}.inset"));
        beveled_edge_count += cap.edge_count;
        commands.push(DocumentCommand::Operation {
            operation: cap.inset_op,
            output_prefix: Some(cap_prefix),
        });
        commands.push(DocumentCommand::Operation {
            operation: cap.transform_op,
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
    let auto_clamp = optional_bool(args, "auto_clamp", false)?;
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
        if let Some(planned) =
            try_plan_bevel_component(&content.mesh, comp, width_f32, segments, false)
        {
            let (op, kernel_op) = (planned.operation, planned.kernel_op);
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
                && let Some(compiled) = compile_planar_cap_chamfers(
                    &content.mesh,
                    &bevel_target,
                    width_f32,
                    output_prefix.as_deref(),
                )
            {
                return Ok(compiled);
            }
            if auto_clamp {
                let res = mesh_model::general_bevel::general_bevel_edges(
                    &content.mesh,
                    comp,
                    width_f32,
                    segments,
                    true,
                )?;
                let mut extra = Map::new();
                extra.insert("kernel_op".into(), json!(res.strategy));
                extra.insert("beveled_edge_count".into(), json!(comp.len()));
                extra.insert("segments".into(), json!(res.segments));
                extra.insert("requested_width".into(), json!(res.requested_width));
                extra.insert("applied_width".into(), json!(res.applied_width));
                extra.insert("clamped".into(), json!(res.clamped));
                extra.insert("bevel_face_count".into(), json!(res.bevel_faces.len()));
                extra.insert("corner_face_count".into(), json!(res.corner_faces.len()));
                return Ok(CompiledVerb {
                    commands: vec![DocumentCommand::Operation {
                        operation: Operation::Game(mesh_model::game::GameOperation::LoadMesh {
                            mesh: Box::new(res.mesh),
                            replace: true,
                            allow_self_intersections: false,
                        }),
                        output_prefix,
                    }],
                    extra_metadata: extra,
                });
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
            && let Some(planned) =
                try_plan_bevel_component(&working, &active, width_f32, segments, has_more)
        {
            let (op, name, count) = (
                planned.operation,
                planned.kernel_op,
                planned.beveled_edge_count,
            );
            if let Some(next_mesh) = planned.evaluated_mesh {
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
                if let Some(planned) =
                    try_plan_bevel_component(&working, sub, width_f32, segments, need_next)
                {
                    let (op, name, count) = (
                        planned.operation,
                        planned.kernel_op,
                        planned.beveled_edge_count,
                    );
                    if let Some(next_mesh) = planned.evaluated_mesh {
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
        && let Some(compiled) = compile_planar_cap_chamfers(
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
            if let Some(planned) =
                try_plan_prismatic_subset(&working, &active, width_f32, segments, has_more)
            {
                let (op, name, count) = (
                    planned.operation,
                    planned.kernel_op,
                    planned.beveled_edge_count,
                );
                if let Some(next_mesh) = planned.evaluated_mesh {
                    working = next_mesh;
                }
                beveled_count += count;
                planned_ops.push((op, name, count));
            }
        }
    }

    if planned_ops.is_empty() {
        if auto_clamp {
            let res = mesh_model::general_bevel::general_bevel_edges(
                &content.mesh,
                &edges,
                width_f32,
                segments,
                true,
            )?;
            let mut extra = Map::new();
            extra.insert("kernel_op".into(), json!(res.strategy));
            extra.insert("beveled_edge_count".into(), json!(edges.len()));
            extra.insert("segments".into(), json!(res.segments));
            extra.insert("requested_width".into(), json!(res.requested_width));
            extra.insert("applied_width".into(), json!(res.applied_width));
            extra.insert("clamped".into(), json!(res.clamped));
            extra.insert("bevel_face_count".into(), json!(res.bevel_faces.len()));
            extra.insert("corner_face_count".into(), json!(res.corner_faces.len()));
            return Ok(CompiledVerb {
                commands: vec![DocumentCommand::Operation {
                    operation: Operation::Game(mesh_model::game::GameOperation::LoadMesh {
                        mesh: Box::new(res.mesh),
                        replace: true,
                        allow_self_intersections: false,
                    }),
                    output_prefix,
                }],
                extra_metadata: extra,
            });
        }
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

pub(super) fn mesh_aabb(mesh: &PolyMesh) -> Option<([f64; 3], [f64; 3])> {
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

    let seam_fillet_width = optional_f64(args, "seam_fillet_width")?;
    let seam_fillet_segments = optional_u32(args, "seam_fillet_segments")?.unwrap_or(2) as usize;
    let seam_fillet_profile = optional_f64(args, "seam_fillet_profile")?.unwrap_or(0.5);
    if let Some(w) = seam_fillet_width {
        if !w.is_finite() || w <= 0.0 {
            return Err("boolean_op 'seam_fillet_width' must be finite and positive".into());
        }
        if !(1..=16).contains(&seam_fillet_segments) {
            return Err("boolean_op 'seam_fillet_segments' must be in 1..=16".into());
        }
        if !seam_fillet_profile.is_finite() || !(0.0..=1.0).contains(&seam_fillet_profile) {
            return Err("boolean_op 'seam_fillet_profile' must be in 0.0..=1.0".into());
        }
    }

    let tool_count = tool_meshes.len();
    let output_prefix = optional_str(args, "output_prefix")?.map(str::to_owned);

    if let Some(width) = seam_fillet_width {
        let opts = mesh_model::SeamFilletOptions {
            width,
            segments: seam_fillet_segments,
            profile: seam_fillet_profile,
            auto_clamp: true,
        };
        let (operands, batched_single_pass): (Vec<PolyMesh>, bool) = if tool_count == 1 {
            (tool_meshes, false)
        } else if let Some(combined) = {
            let refs: Vec<&PolyMesh> = tool_meshes.iter().collect();
            merge_disjoint_meshes(&refs)
        } {
            (vec![combined], true)
        } else {
            let chunks = pack_disjoint_boolean_chunks(tool_meshes, MAX_BOOLEAN_CHUNK_TRIANGLES);
            let single = chunks.len() == 1;
            (chunks, single)
        };

        let mut current = content.mesh.clone();
        let quad_faces: Vec<FaceId> = current
            .faces
            .iter()
            .filter_map(|(&fid, face)| face.quad_diagonal.is_some().then_some(fid))
            .collect();
        let triangulated_quad_count = quad_faces.len();
        for chunk in quad_faces.chunks(MAX_TRIANGULATE_FACES_BATCH) {
            let (_plan, next) = mesh_model::plan_and_evaluate(
                &current,
                &Operation::TriangulateFaces {
                    faces: chunk.to_vec(),
                },
            )?;
            current = next;
        }

        let boolean_pass_count = operands.len();
        let face_count_before = current.faces.len();
        let mut total_seam_edges = 0usize;
        let mut total_filleted_edges = 0usize;
        let mut total_clamped_edges = 0usize;
        let mut min_eff_width = f64::INFINITY;
        let mut max_eff_width = 0.0f64;

        for operand in &operands {
            let (next, report) =
                mesh_model::boolean_with_seam_fillet(&current, operand, kind, &opts)?;
            total_seam_edges += report.seam_edge_count;
            total_filleted_edges += report.filleted_edge_count;
            total_clamped_edges += report.clamped_edge_count;
            if report.filleted_edge_count > 0 {
                min_eff_width = min_eff_width.min(report.effective_min_width);
                max_eff_width = max_eff_width.max(report.effective_max_width);
            }
            current = next;
        }
        let face_count_after = current.faces.len();
        let effective_min_width = if min_eff_width.is_finite() {
            min_eff_width
        } else {
            0.0
        };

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
        extra.insert(
            "seam_fillet".into(),
            json!({
                "width": width,
                "segments": seam_fillet_segments,
                "profile": seam_fillet_profile,
                "seam_edge_count": total_seam_edges,
                "filleted_edge_count": total_filleted_edges,
                "clamped_edge_count": total_clamped_edges,
                "effective_min_width": effective_min_width,
                "effective_max_width": max_eff_width,
                "face_count_before": face_count_before,
                "face_count_after": face_count_after,
            }),
        );
        return Ok(CompiledVerb {
            commands: vec![DocumentCommand::Operation {
                operation: Operation::Game(mesh_model::game::GameOperation::LoadMesh {
                    mesh: Box::new(current),
                    replace: true,
                    allow_self_intersections: false,
                }),
                output_prefix,
            }],
            extra_metadata: extra,
        });
    }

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
        "mirror_weld" => return compile_mirror_weld(content, args),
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

fn compile_mirror_weld(content: &Content, args: &Map<String, Value>) -> Result<CompiledVerb> {
    let output_prefix = optional_str(args, "output_prefix")?.map(str::to_owned);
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
    Ok(CompiledVerb {
        commands: vec![DocumentCommand::Operation {
            operation: Operation::Game(mesh_model::game::GameOperation::LoadMesh {
                mesh: Box::new(report.mesh),
                replace: true,
                allow_self_intersections: false,
            }),
            output_prefix,
        }],
        extra_metadata: extra,
    })
}

fn compile_build_primitive(content: &Content, args: &Map<String, Value>) -> Result<CompiledVerb> {
    let primitive = crate::mcp::tools::build_primitive_from_args(args)?;
    let output_prefix = optional_str(args, "output_prefix")?.map(str::to_owned);
    let mut commands = vec![DocumentCommand::Operation {
        operation: Operation::Primitive(primitive.clone()),
        output_prefix,
    }];
    if content.mesh.faces.is_empty() && matches!(primitive, Primitive::Box { .. }) {
        for (role, normal) in [
            ("top", [0.0, 0.0, 1.0]),
            ("bottom", [0.0, 0.0, -1.0]),
            ("front", [0.0, 1.0, 0.0]),
            ("back", [0.0, -1.0, 0.0]),
            ("right", [1.0, 0.0, 0.0]),
            ("left", [-1.0, 0.0, 0.0]),
        ] {
            commands.push(DocumentCommand::SelectNormal {
                name: role.to_owned(),
                normal,
                min_dot: 0.9,
            });
        }
    }
    Ok(CompiledVerb {
        commands,
        extra_metadata: Map::new(),
    })
}

fn parse_unit_f32_arg(args: &Map<String, Value>, key: &str, default: f64) -> Result<f32> {
    let val = optional_f64(args, key)?.unwrap_or(default);
    if !val.is_finite() || !(0.0..=1.0).contains(&val) {
        return Err(format!("field {key:?} must be in 0.0..=1.0 (got {val})").into());
    }
    Ok(val as f32)
}

fn parse_texture_ref_arg(
    args: &Map<String, Value>,
    key: &str,
) -> Result<Option<mesh_model::game::export::TextureReference>> {
    let Some(uri) = optional_str(args, key)? else {
        return Ok(None);
    };
    if uri.is_empty() || uri.len() > 4096 || uri.chars().any(char::is_control) {
        return Err(format!(
            "field {key:?} must be a non-empty URI (<= 4096 chars, no control chars)"
        )
        .into());
    }
    Ok(Some(mesh_model::game::export::TextureReference {
        uri: uri.to_owned(),
        tex_coord: 0,
    }))
}

fn compile_assign_material_transactional(
    content: &Content,
    args: &Map<String, Value>,
) -> Result<CompiledVerb> {
    use mesh_model::game::export::{AlphaMode, Material};

    let raw_name = require_str(args, "name")?.trim();
    if raw_name.is_empty() || raw_name.len() > 128 {
        return Err("assign_material 'name' must be a non-empty string (<= 128 chars)".into());
    }
    let name = raw_name.to_owned();

    let base_color: [f32; 4] = match args.get("base_color") {
        None | Some(Value::Null) => [0.8, 0.8, 0.8, 1.0],
        Some(v) => {
            let arr: Vec<f64> = serde_json::from_value(v.clone())
                .map_err(|e| format!("field \"base_color\" must be [r,g,b] or [r,g,b,a]: {e}"))?;
            if !matches!(arr.len(), 3 | 4) {
                return Err("field \"base_color\" must have 3 or 4 components in 0..=1".into());
            }
            if arr
                .iter()
                .any(|x| !x.is_finite() || !(0.0..=1.0).contains(x))
            {
                return Err("field \"base_color\" components must be finite and in 0..=1".into());
            }
            [
                arr[0] as f32,
                arr[1] as f32,
                arr[2] as f32,
                arr.get(3).copied().unwrap_or(1.0) as f32,
            ]
        }
    };
    let metallic = parse_unit_f32_arg(args, "metallic", 0.0)?;
    let roughness = parse_unit_f32_arg(args, "roughness", 0.5)?;
    let emissive: [f32; 3] = match args.get("emissive") {
        None | Some(Value::Null) => [0.0, 0.0, 0.0],
        Some(v) => {
            let arr: [f64; 3] = serde_json::from_value(v.clone())
                .map_err(|e| format!("field \"emissive\" must be [r, g, b]: {e}"))?;
            if arr
                .iter()
                .any(|x| !x.is_finite() || !(0.0..=1.0).contains(x))
            {
                return Err("field \"emissive\" components must be finite and in 0..=1".into());
            }
            [arr[0] as f32, arr[1] as f32, arr[2] as f32]
        }
    };
    let double_sided = optional_bool(args, "double_sided", false)?;
    let alpha_mode = match optional_str(args, "alpha_mode")?.unwrap_or("opaque") {
        "opaque" => AlphaMode::Opaque,
        "mask" => AlphaMode::Mask,
        "blend" => AlphaMode::Blend,
        other => {
            return Err(format!(
                "invalid alpha_mode {other:?}; expected \"opaque\", \"mask\", or \"blend\""
            )
            .into());
        }
    };
    let alpha_cutoff = match optional_f64(args, "alpha_cutoff")? {
        Some(v) => {
            if !v.is_finite() || !(0.0..=1.0).contains(&v) {
                return Err(format!("field \"alpha_cutoff\" must be in 0..=1 (got {v})").into());
            }
            v as f32
        }
        None => 0.5,
    };
    let base_color_texture = parse_texture_ref_arg(args, "base_color_texture")?;
    let metallic_roughness_texture = parse_texture_ref_arg(args, "metallic_roughness_texture")?;
    let normal_texture = parse_texture_ref_arg(args, "normal_texture")?;
    let occlusion_texture = parse_texture_ref_arg(args, "occlusion_texture")?;
    let normal_scale = match optional_f64(args, "normal_scale")? {
        Some(v) => {
            if !v.is_finite() || v < 0.0 {
                return Err(format!("field \"normal_scale\" must be >= 0 (got {v})").into());
            }
            Some(v as f32)
        }
        None => None,
    };
    let occlusion_strength = match optional_f64(args, "occlusion_strength")? {
        Some(v) => {
            if !v.is_finite() || !(0.0..=1.0).contains(&v) {
                return Err(
                    format!("field \"occlusion_strength\" must be in 0..=1 (got {v})").into(),
                );
            }
            Some(v as f32)
        }
        None => None,
    };

    let target_opt = optional_str(args, "target")?;
    let faces_opt = parse_face_ids_arg(args)?;
    if target_opt.is_some() && faces_opt.is_some() {
        return Err("assign_material accepts either 'target' or 'faces', not both".into());
    }
    let (faces, targeting_all) = if let Some(explicit) = faces_opt {
        if explicit.is_empty() {
            return Err("assign_material 'faces' must be non-empty".into());
        }
        let unique: BTreeSet<FaceId> = explicit.iter().copied().collect();
        let all = !content.mesh.faces.is_empty() && unique.len() == content.mesh.faces.len();
        (explicit, all)
    } else {
        match target_opt {
            None | Some("all") | Some("$all") => {
                if content.mesh.faces.is_empty() {
                    return Err(
                        "assign_material requires a non-empty mesh; build geometry first".into(),
                    );
                }
                (content.mesh.faces.keys().copied().collect(), true)
            }
            Some(target_name) => {
                let resolved = match resolve_target_faces(content, Some(target_name)) {
                    Ok(f) => f,
                    Err(_) => resolve_named_entities(content, target_name)?
                        .into_iter()
                        .filter_map(|e| match e {
                            EntityRef::Face(id) => Some(id),
                            _ => None,
                        })
                        .collect(),
                };
                if resolved.is_empty() {
                    return Err(format!(
                        "assign_material target {target_name:?} resolved zero faces"
                    )
                    .into());
                }
                let unique: BTreeSet<FaceId> = resolved.iter().copied().collect();
                let all = unique.len() == content.mesh.faces.len();
                (resolved, all)
            }
        }
    };

    let assets = &content.game_assets;
    let slot = if let Some(explicit) = optional_u32(args, "slot")? {
        explicit
    } else if let Some(&existing) = assets.material_names.get(&name) {
        existing
    } else if targeting_all {
        if assets.materials.is_empty() {
            0
        } else {
            assets
                .materials
                .keys()
                .copied()
                .max()
                .and_then(|m| m.checked_add(1))
                .ok_or("material slot counter exhausted")?
        }
    } else if assets.materials.is_empty() {
        let slot_zero_in_use = content.mesh.faces.values().any(|f| f.material == 0);
        u32::from(slot_zero_in_use)
    } else {
        assets
            .materials
            .keys()
            .copied()
            .max()
            .and_then(|m| m.checked_add(1))
            .ok_or("material slot counter exhausted")?
    };

    let material = Material {
        base_color,
        metallic,
        roughness,
        double_sided,
        alpha_mode: Some(alpha_mode),
        alpha_cutoff,
        base_color_texture,
        metallic_roughness_texture,
        normal_texture,
        occlusion_texture,
        name: Some(name.clone()),
        emissive_factor: emissive,
        normal_scale,
        occlusion_strength,
        ..Material::default()
    };

    let mut updated_assets = assets.clone();
    updated_assets
        .material_names
        .retain(|k, v| *v != slot || k == &name);
    updated_assets.materials.insert(slot, material);
    updated_assets.material_names.insert(name.clone(), slot);

    let mut extra = Map::new();
    extra.insert("slot".into(), json!(slot));
    extra.insert("name".into(), json!(name));
    extra.insert("assigned_faces".into(), json!(faces.len()));
    Ok(CompiledVerb {
        commands: vec![
            DocumentCommand::Operation {
                operation: Operation::SetMaterial {
                    faces,
                    material: slot,
                },
                output_prefix: None,
            },
            DocumentCommand::SetGameAssets {
                state: Box::new(updated_assets),
            },
        ],
        extra_metadata: extra,
    })
}

fn compile_remesh_mesh(content: &Content, args: &Map<String, Value>) -> Result<CompiledVerb> {
    if content.mesh.faces.is_empty() || content.mesh.vertices.is_empty() {
        return Err(
            "remesh_mesh requires a non-empty active mesh; build or import geometry first".into(),
        );
    }
    let mode = optional_str(args, "mode")?.unwrap_or("isotropic");
    let output_prefix = optional_str(args, "output_prefix")?
        .map(str::to_owned)
        .or_else(|| Some("remeshed".to_owned()));

    let remeshed_mesh = match mode {
        "voxel_shrinkwrap" => {
            let resolution = optional_u32(args, "resolution")?.unwrap_or(48);
            if !(12..=128).contains(&resolution) {
                return Err(format!(
                    "remesh_mesh(mode='voxel_shrinkwrap') 'resolution' must be in 12..=128 (got {resolution})"
                )
                .into());
            }
            let offset_f64 = optional_f64(args, "offset")?.unwrap_or(0.0);
            if !offset_f64.is_finite() {
                return Err("remesh_mesh 'offset' must be finite".into());
            }
            let shell_thickness = match optional_f64(args, "shell_thickness")? {
                None => None,
                Some(v) => {
                    if !v.is_finite() || v <= 0.0 {
                        return Err(format!(
                            "remesh_mesh 'shell_thickness' must be finite and > 0 (got {v})"
                        )
                        .into());
                    }
                    Some(v as f32)
                }
            };
            let opts = mesh_model::game::VoxelRemeshOptions {
                resolution: resolution as usize,
                offset: offset_f64 as f32,
                shell_thickness,
                ..Default::default()
            };
            mesh_model::game::voxel_remesh_mesh(&content.mesh, &opts)?.mesh
        }
        "isotropic" => {
            let target_edge_length = match optional_f64(args, "target_edge_length")? {
                None => None,
                Some(v) => {
                    if !v.is_finite() || v <= 0.0 {
                        return Err(format!(
                            "remesh_mesh 'target_edge_length' must be > 0 (got {v})"
                        )
                        .into());
                    }
                    Some(v as f32)
                }
            };
            let iterations = optional_u32(args, "iterations")?.unwrap_or(5);
            if !(1..=20).contains(&iterations) {
                return Err(format!(
                    "remesh_mesh 'iterations' must be in 1..=20 (got {iterations})"
                )
                .into());
            }
            let feature_angle_deg = optional_f64(args, "feature_angle_deg")?.unwrap_or(30.0);
            if !feature_angle_deg.is_finite() || !(0.0..=180.0).contains(&feature_angle_deg) {
                return Err(format!(
                    "remesh_mesh 'feature_angle_deg' must be in 0..=180 (got {feature_angle_deg})"
                )
                .into());
            }
            let relaxation = optional_f64(args, "relaxation")?.unwrap_or(0.5);
            if !relaxation.is_finite() || !(0.0..=1.0).contains(&relaxation) {
                return Err(format!(
                    "remesh_mesh 'relaxation' must be in 0..=1 (got {relaxation})"
                )
                .into());
            }
            let project_to_surface = optional_bool(args, "project_to_surface", true)?;
            let max_triangles = optional_u64(args, "max_triangles")?.unwrap_or(50_000);
            if !(100..=250_000).contains(&max_triangles) {
                return Err(format!(
                    "remesh_mesh 'max_triangles' must be in 100..=250000 (got {max_triangles})"
                )
                .into());
            }
            let opts = mesh_model::remesh::IsotropicRemeshOptions {
                target_edge_length,
                iterations,
                feature_angle_deg: feature_angle_deg as f32,
                relaxation: relaxation as f32,
                project_to_surface,
                max_triangles: max_triangles as usize,
            };
            mesh_model::remesh::isotropic_remesh(&content.mesh, &opts)?.mesh
        }
        other => {
            return Err(format!(
                "invalid remesh_mesh mode {other:?}; expected \"isotropic\" or \"voxel_shrinkwrap\""
            )
            .into());
        }
    };

    let mut commands = vec![DocumentCommand::Operation {
        operation: Operation::Game(mesh_model::game::GameOperation::LoadMesh {
            mesh: Box::new(remeshed_mesh),
            replace: true,
            allow_self_intersections: false,
        }),
        output_prefix,
    }];
    if !content.game_assets.lods.is_empty()
        || !content.game_assets.colliders.is_empty()
        || content.game_assets.character_skin.is_some()
    {
        let mut updated_assets = content.game_assets.clone();
        updated_assets.lods.clear();
        updated_assets.colliders.clear();
        updated_assets.character_skin = None;
        commands.push(DocumentCommand::SetGameAssets {
            state: Box::new(updated_assets),
        });
    }

    let mut extra = Map::new();
    extra.insert("mode".into(), json!(mode));
    Ok(CompiledVerb {
        commands,
        extra_metadata: extra,
    })
}

fn compile_generate_lods(content: &Content, args: &Map<String, Value>) -> Result<CompiledVerb> {
    use mesh_model::game::derived::{LodMethod, LodOptions, lod_chain_with_options};

    let source = &content.mesh;
    if source.faces.is_empty() || source.vertices.is_empty() {
        return Err("generate_lods requires a non-empty mesh; build geometry first".into());
    }
    let source_triangles = mesh_model::triangulate(source)?.mesh.triangles.len();
    if source_triangles == 0 {
        return Err("generate_lods requires a mesh with at least 1 triangle".into());
    }

    let ratios_opt = args.get("ratios").filter(|v| !v.is_null());
    let targets_opt = args.get("targets").filter(|v| !v.is_null());
    if ratios_opt.is_some() && targets_opt.is_some() {
        return Err("generate_lods accepts either 'ratios' or 'targets', not both".into());
    }
    let targets: Vec<usize> = if let Some(tval) = targets_opt {
        let raw: Vec<u64> = serde_json::from_value(tval.clone())
            .map_err(|e| format!("field \"targets\" must be an array of positive integers: {e}"))?;
        if !(1..=8).contains(&raw.len()) {
            return Err(format!(
                "generate_lods 'targets' requires 1..=8 levels (got {})",
                raw.len()
            )
            .into());
        }
        let mut parsed = Vec::with_capacity(raw.len());
        for &n in &raw {
            let count = usize::try_from(n).map_err(|_| "LOD target exceeds usize")?;
            if count < 4 {
                return Err(format!("generate_lods target must be >= 4 (got {count})").into());
            }
            parsed.push(count);
        }
        if parsed.windows(2).any(|w| w[1] >= w[0]) {
            return Err("generate_lods 'targets' must be strictly decreasing".into());
        }
        parsed
    } else {
        let ratios: Vec<f64> = if let Some(rval) = ratios_opt {
            serde_json::from_value(rval.clone())
                .map_err(|e| format!("field \"ratios\" must be an array of numbers: {e}"))?
        } else {
            vec![0.5, 0.25]
        };
        if !(1..=8).contains(&ratios.len()) {
            return Err(format!(
                "generate_lods 'ratios' requires 1..=8 levels (got {})",
                ratios.len()
            )
            .into());
        }
        for &r in &ratios {
            if !r.is_finite() || r <= 0.05 || r >= 0.99 {
                return Err(format!(
                    "generate_lods ratios must be finite and in (0.05, 0.99) (got {r})"
                )
                .into());
            }
        }
        let max_target = source_triangles.saturating_sub(1).max(4);
        let mut derived = Vec::with_capacity(ratios.len());
        for r in ratios {
            let raw = ((source_triangles as f64) * r).round() as usize;
            let clamped = raw.clamp(4, max_target);
            match derived.last().copied() {
                Some(prev) if clamped >= prev => {
                    if prev > 4 {
                        derived.push(prev - 1);
                    }
                }
                _ => derived.push(clamped),
            }
        }
        if derived.is_empty() {
            derived.push(source_triangles.clamp(1, 4));
        }
        derived
    };

    let method = match optional_str(args, "method")?.unwrap_or("qem") {
        "qem" => LodMethod::Qem,
        "quad_aware" => LodMethod::QuadAware,
        "midpoint" => LodMethod::Midpoint,
        other => {
            return Err(format!(
                "invalid generate_lods method {other:?}; expected \"qem\", \"quad_aware\", or \"midpoint\""
            )
            .into());
        }
    };
    let preserve_material_boundaries = optional_bool(args, "preserve_material_boundaries", true)?;
    let default_diag = mesh_bounds_f64(source).map_or(1.0, |(lo, hi)| {
        let dx = hi[0] - lo[0];
        let dy = hi[1] - lo[1];
        let dz = hi[2] - lo[2];
        (dx * dx + dy * dy + dz * dz).sqrt().max(1.0)
    });
    let max_error = optional_f64(args, "max_error")?.unwrap_or(default_diag) as f32;
    if !max_error.is_finite() || max_error <= 0.0 {
        return Err("generate_lods 'max_error' must be finite and positive".into());
    }
    let lod_options = LodOptions {
        method,
        attribute_weight: if preserve_material_boundaries {
            1.0
        } else {
            0.0
        },
        ..LodOptions::default()
    };
    let quality_lods = lod_chain_with_options(source, &targets, max_error, &lod_options)?;
    let stored_lods: Vec<mesh_document::DocumentLod> = quality_lods
        .into_iter()
        .enumerate()
        .map(|(idx, q)| mesh_document::DocumentLod {
            level: idx + 1,
            target_triangles: q.lod.requested_triangles,
            actual_triangles: q.lod.actual_triangles,
            mesh: q.lod.mesh,
            max_distance_error: q.max_cluster_error as f32,
            max_normal_error_deg: 0.0,
            source_revision: 0,
        })
        .collect();
    let lod_count = stored_lods.len();
    let mut updated_assets = content.game_assets.clone();
    updated_assets.lods = stored_lods;

    let mut extra = Map::new();
    extra.insert("lod_count".into(), json!(lod_count));
    Ok(CompiledVerb {
        commands: vec![DocumentCommand::SetGameAssets {
            state: Box::new(updated_assets),
        }],
        extra_metadata: extra,
    })
}

fn compile_build_collision_hull(
    content: &Content,
    args: &Map<String, Value>,
) -> Result<CompiledVerb> {
    use mesh_model::collision::{
        AutoCollisionMode, VhacdOptions, decompose_convex_vhacd, fit_collision,
    };

    let source = &content.mesh;
    if source.faces.is_empty() || source.vertices.is_empty() {
        return Err("build_collision_hull requires a non-empty mesh; build geometry first".into());
    }
    let mode_str = optional_str(args, "mode")?.unwrap_or("convex_hull");
    let mode = match mode_str {
        "convex_hull" => AutoCollisionMode::ConvexHull,
        "box" => AutoCollisionMode::Box,
        "obb" => AutoCollisionMode::Obb,
        "capsule" => AutoCollisionMode::Capsule,
        "compound_convex" => AutoCollisionMode::CompoundConvex,
        "vhacd" => AutoCollisionMode::Vhacd,
        other => {
            return Err(format!(
                "invalid build_collision_hull mode {other:?}; expected convex_hull, box, obb, capsule, compound_convex, or vhacd"
            )
            .into());
        }
    };
    let max_parts = optional_u32(args, "max_parts")?.unwrap_or(8);
    if !(1..=32).contains(&max_parts) {
        return Err(format!(
            "build_collision_hull 'max_parts' must be in 1..=32 (got {max_parts})"
        )
        .into());
    }
    let max_hull_vertices = optional_u32(args, "max_hull_vertices")?.unwrap_or(32);
    if !(8..=64).contains(&max_hull_vertices) {
        return Err(format!(
            "build_collision_hull 'max_hull_vertices' must be in 8..=64 (got {max_hull_vertices})"
        )
        .into());
    }
    let max_concavity = optional_f64(args, "max_concavity")?.unwrap_or(0.03);
    if !max_concavity.is_finite() || !(0.0..=1.0).contains(&max_concavity) {
        return Err(format!(
            "build_collision_hull 'max_concavity' must be in 0..=1 (got {max_concavity})"
        )
        .into());
    }
    let resolution_splits = optional_u32(args, "resolution_splits")?.unwrap_or(8);
    if !(1..=32).contains(&resolution_splits) {
        return Err(format!(
            "build_collision_hull 'resolution_splits' must be in 1..=32 (got {resolution_splits})"
        )
        .into());
    }
    let min_thickness_f64 = optional_f64(args, "min_thickness")?.unwrap_or(0.01);
    if !min_thickness_f64.is_finite() || min_thickness_f64 <= 0.0 {
        return Err("build_collision_hull 'min_thickness' must be positive".into());
    }
    let name_prefix = optional_str(args, "name_prefix")?.unwrap_or("asset").trim();
    if name_prefix.is_empty() || name_prefix.len() > 64 {
        return Err(
            "build_collision_hull 'name_prefix' must be a non-empty string (<= 64 chars)".into(),
        );
    }
    let append = optional_bool(args, "append", false)?;

    let fitted_parts = if mode == AutoCollisionMode::Vhacd {
        let vhacd_opts = VhacdOptions {
            max_hulls: max_parts as usize,
            max_concavity,
            max_vertices_per_hull: max_hull_vertices as usize,
            resolution_splits: resolution_splits as usize,
        };
        let mut parts = decompose_convex_vhacd(source, &vhacd_opts)?;
        for (idx, part) in parts.iter_mut().enumerate() {
            part.name = format!("UCX_{name_prefix}_{idx:02}");
        }
        parts
    } else {
        fit_collision(
            source,
            mode,
            max_parts as usize,
            max_hull_vertices as usize,
            min_thickness_f64 as f32,
            name_prefix,
        )?
        .parts
    };

    let new_colliders: Vec<mesh_document::DocumentCollider> = fitted_parts
        .into_iter()
        .map(|part| {
            let bounds = mesh_bounds_f64(&part.mesh).map_or(([0.0; 3], [0.0; 3]), |(lo, hi)| {
                (
                    [lo[0] as f32, lo[1] as f32, lo[2] as f32],
                    [hi[0] as f32, hi[1] as f32, hi[2] as f32],
                )
            });
            mesh_document::DocumentCollider {
                name: part.name,
                kind: part.kind,
                mesh: part.mesh,
                bounds,
                source_revision: 0,
            }
        })
        .collect();
    let collider_count = new_colliders.len();
    let mut updated_assets = content.game_assets.clone();
    if append {
        updated_assets.colliders.extend(new_colliders);
    } else {
        updated_assets.colliders = new_colliders;
    }

    let mut extra = Map::new();
    extra.insert("mode".into(), json!(mode_str));
    extra.insert("collider_count".into(), json!(collider_count));
    Ok(CompiledVerb {
        commands: vec![DocumentCommand::SetGameAssets {
            state: Box::new(updated_assets),
        }],
        extra_metadata: extra,
    })
}

fn mesh_bounds_f64(mesh: &PolyMesh) -> Option<([f64; 3], [f64; 3])> {
    let mut iter = mesh.vertices.values();
    let first = iter.next()?;
    let mut lo = [
        f64::from(first[0]),
        f64::from(first[1]),
        f64::from(first[2]),
    ];
    let mut hi = lo;
    for p in iter {
        for k in 0..3 {
            let v = f64::from(p[k]);
            lo[k] = lo[k].min(v);
            hi[k] = hi[k].max(v);
        }
    }
    Some((lo, hi))
}

/// Shared flat-verb compiler used by top-level MCP modeling verbs and `explore_variants` `steps`.
pub(crate) fn compile_verb(
    content: &Content,
    verb: &str,
    args: &Map<String, Value>,
) -> Result<CompiledVerb> {
    match verb {
        "build_primitive" => compile_build_primitive(content, args),
        "select_geometry" => compile_select_geometry(args),
        "extrude_faces" => compile_extrude_faces(content, args),
        "inset_faces" => compile_inset_faces(content, args),
        "bevel_edges" => compile_bevel_edges(content, args),
        "boolean_op" => compile_boolean_op(content, args),
        "sketch_extrude" => compile_sketch_extrude(args),
        "transform_or_pattern" => compile_transform_or_pattern(content, args),
        "mirror_weld" => compile_mirror_weld(content, args),
        "subdivide_or_smooth" => compile_subdivide_or_smooth(content, args),
        "assign_material" => compile_assign_material_transactional(content, args),
        "remesh_mesh" => compile_remesh_mesh(content, args),
        "generate_lods" => compile_generate_lods(content, args),
        "build_collision_hull" => compile_build_collision_hull(content, args),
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
    let res = session
        .apply_or_prepare_commands_with_assets(
            request_id,
            expected_revision,
            commands,
            prepare_only,
            detail,
            |_mesh, _rev, assets| {
                assets.lods.clear();
                assets.colliders.clear();
                assets.character_skin = None;
                Ok(())
            },
        )
        .map_err(crate::mcp::tools::sanitize_mcp_error)?;

    let after_rev = session.document.revision();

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
