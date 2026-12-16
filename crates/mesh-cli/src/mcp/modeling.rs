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
use std::collections::{BTreeMap, BTreeSet};

#[path = "modeling_cad.rs"]
mod cad;

const SHARP_EDGE_MAX_DOT: f64 = 0.999;
const IDENTITY_F32: [[f32; 3]; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
const MAX_BATCHED_BOOLEAN_TOOLS: usize = 32;

pub(crate) struct CompiledVerb {
    pub(crate) commands: Vec<DocumentCommand>,
    pub(crate) extra_metadata: Map<String, Value>,
}

pub(crate) fn is_modeling_tool(name: &str) -> bool {
    cad::is_cad_tool(name)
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
            "Chamfer (segments=1) or round-bevel (segments>1) sharp edges from a named edge/face selection or all sharp edges of the current mesh.",
            json!({
                "type": "object",
                "properties": {
                    "target": { "type": "string", "description": "Edge or face selection/output name (e.g. '$top', '$body.faces'), or 'all' (default: all sharp edges of the mesh)." },
                    "width": { "type": "number", "exclusiveMinimum": 0.0, "description": "Positive bevel width." },
                    "segments": { "type": "integer", "minimum": 1, "maximum": 16, "default": 1, "description": "1 = flat chamfer (connected_bevel); 2..=16 = rounded_bevel." },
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
            "Run an atomic exact solid Boolean (union, difference, or intersection) against one primitive 'tool' or a batched 'tools' array (1..=32 primitives). Disjoint tools are automatically merged into a single BooleanSolid pass for 3x-4x speedup; overlapping tools fall back to sequential atomic passes.",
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
            "Translate, rotate, scale, mirror, or pattern (linear_array, radial_array) the entire mesh or a named selection in one atomic transaction.",
            json!({
                "type": "object",
                "properties": {
                    "mode": { "type": "string", "enum": ["translate", "rotate", "scale", "mirror", "linear_array", "radial_array"] },
                    "target": { "type": "string", "description": "Optional selection/output name (auto-prefixed with '$') or 'all' (default: all vertices/faces of the mesh)." },
                    "offset": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3, "description": "Translation vector for translate (or spacing alias for linear_array)." },
                    "axis": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3, "description": "Rotation or radial_array axis direction (default [0, 0, 1])." },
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
            "Run 1..=3 chained Catmull-Clark subdivision passes over all faces or a named component selection in one atomic transaction.",
            json!({
                "type": "object",
                "properties": {
                    "levels": { "type": "integer", "minimum": 1, "maximum": 3, "default": 1, "description": "Number of Catmull-Clark subdivision passes (1..=3)." },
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
    defs.extend(cad::definitions());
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

fn face_normal_f64(mesh: &PolyMesh, face_id: FaceId) -> Result<[f64; 3]> {
    let face = mesh
        .faces
        .get(&face_id)
        .ok_or_else(|| format!("face {} not found in mesh", face_id.0))?;
    let outer_end = face
        .hole_starts
        .first()
        .map_or(face.vertices.len(), |&n| n as usize);
    let outer = &face.vertices[..outer_end];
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
    normalize_f64(n, "face normal")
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

    let plan = mesh_model::plan(&PolyMesh::default(), &Operation::Primitive(primitive))?;
    let mut mesh = mesh_model::evaluate_reference(&plan)?;

    let has_rot = rotation_deg.iter().any(|&a| a != 0.0);
    let has_trans = center.iter().any(|&c| c != 0.0);
    if has_rot || has_trans {
        let rot = if has_rot {
            euler_xyz_matrix_f64(rotation_deg)
        } else {
            [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]
        };
        for pos in mesh.vertices.values_mut() {
            let p = [f64::from(pos[0]), f64::from(pos[1]), f64::from(pos[2])];
            let r = if has_rot { mat_mul_vec3(&rot, p) } else { p };
            let moved = [r[0] + center[0], r[1] + center[1], r[2] + center[2]];
            *pos = to_f32_vec3(moved, "boolean tool vertex")?;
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
) -> Option<(Operation, &'static str, mesh_model::OperationPlan)> {
    let candidates: Vec<(Operation, &'static str)> = if segments == 1 {
        vec![
            (
                Operation::ConnectedBevel {
                    edges: edges.to_vec(),
                    width,
                },
                "connected_bevel",
            ),
            (
                Operation::BevelEdges {
                    edges: edges.to_vec(),
                    width,
                },
                "bevel_edges",
            ),
            (
                Operation::ChamferNetwork {
                    edges: edges.to_vec(),
                    width,
                },
                "chamfer_network",
            ),
            (
                Operation::LocalBevel {
                    edges: edges.to_vec(),
                    width,
                    segments: 1,
                },
                "local_bevel",
            ),
        ]
    } else {
        vec![
            (
                Operation::RoundedBevel {
                    edges: edges.to_vec(),
                    width,
                    segments,
                },
                "rounded_bevel",
            ),
            (
                Operation::LocalBevel {
                    edges: edges.to_vec(),
                    width,
                    segments,
                },
                "local_bevel",
            ),
        ]
    };
    for (op, name) in candidates {
        if let Ok(plan) = mesh_model::plan(mesh, &op) {
            return Some((op, name, plan));
        }
    }
    None
}

fn filter_trivalent_edges(mesh: &PolyMesh, edges: &[EdgeId]) -> Vec<EdgeId> {
    let mut edge_deg: BTreeMap<VertexId, usize> = BTreeMap::new();
    for edge in mesh.edges.values() {
        for v in edge.vertices {
            *edge_deg.entry(v).or_default() += 1;
        }
    }
    let mut face_deg: BTreeMap<VertexId, usize> = BTreeMap::new();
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

fn try_plan_prismatic_subset(
    mesh: &PolyMesh,
    edges: &[EdgeId],
    width: f32,
    segments: u32,
) -> Option<(Operation, &'static str, usize, mesh_model::OperationPlan)> {
    let mut chosen = Vec::new();
    let mut used_verts = BTreeSet::new();
    for &eid in edges {
        if chosen.len() >= 32 {
            break;
        }
        let Some(edge) = mesh.edges.get(&eid) else {
            continue;
        };
        if edge.vertices.iter().any(|v| used_verts.contains(v)) {
            continue;
        }
        let single = Operation::PrismaticBevel {
            edges: vec![eid],
            width,
            segments,
            attribute_policy: BevelAttributePolicy::GeneratedCharts,
        };
        if mesh_model::plan(mesh, &single).is_ok() {
            used_verts.extend(edge.vertices);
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
    let plan = mesh_model::plan(mesh, &op).ok()?;
    Some((op, "prismatic_bevel", count, plan))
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

    let (edges, allow_partial_filter): (Vec<EdgeId>, bool) = match optional_str(args, "target")? {
        None | Some("all") | Some("$all") => (find_sharp_edges(&content.mesh, None)?, true),
        Some(target_name) => {
            let entities = resolve_named_entities(content, target_name)?;
            if entities.iter().all(|e| matches!(e, EntityRef::Edge(_))) {
                (
                    entities
                        .into_iter()
                        .filter_map(|e| match e {
                            EntityRef::Edge(id) => Some(id),
                            _ => None,
                        })
                        .collect(),
                    false,
                )
            } else if entities.iter().all(|e| matches!(e, EntityRef::Face(_))) {
                let face_set: BTreeSet<FaceId> = entities
                    .into_iter()
                    .filter_map(|e| match e {
                        EntityRef::Face(id) => Some(id),
                        _ => None,
                    })
                    .collect();
                (find_sharp_edges(&content.mesh, Some(&face_set))?, true)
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
        if let Some((op, kernel_op, _plan)) =
            try_plan_bevel_component(&content.mesh, comp, width_f32, segments)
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
    let mut working = content.mesh.clone();
    let mut planned_ops: Vec<(Operation, &'static str, usize)> = Vec::new();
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
        if let Some((op, name, plan)) =
            try_plan_bevel_component(&working, &active, width_f32, segments)
        {
            let count = active.len();
            if has_more && let Ok(next_mesh) = mesh_model::evaluate_reference(&plan) {
                working = next_mesh;
            }
            beveled_count += count;
            planned_ops.push((op, name, count));
            continue;
        }
        if !allow_partial_filter {
            continue;
        }
        // Try clean trivalent sub-components first, then disjoint prismatic edges (supports holed end caps).
        let trivalent = filter_trivalent_edges(&working, &active);
        let mut handled_any = false;
        if !trivalent.is_empty() && trivalent.len() < active.len() {
            let sub_comps = connected_edge_components(&working, &trivalent);
            for (sidx, sub) in sub_comps.iter().enumerate() {
                if let Some((op, name, plan)) =
                    try_plan_bevel_component(&working, sub, width_f32, segments)
                {
                    let count = sub.len();
                    if (has_more || sidx + 1 < sub_comps.len())
                        && let Ok(next_mesh) = mesh_model::evaluate_reference(&plan)
                    {
                        working = next_mesh;
                    }
                    beveled_count += count;
                    planned_ops.push((op, name, count));
                    handled_any = true;
                }
            }
        }
        if !handled_any
            && let Some((op, name, count, plan)) =
                try_plan_prismatic_subset(&working, &active, width_f32, segments)
        {
            if has_more && let Ok(next_mesh) = mesh_model::evaluate_reference(&plan) {
                working = next_mesh;
            }
            beveled_count += count;
            planned_ops.push((op, name, count));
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

fn merge_disjoint_meshes(meshes: &[PolyMesh]) -> Option<PolyMesh> {
    let total_tris: usize = meshes
        .iter()
        .flat_map(|m| m.faces.values())
        .map(|f| f.vertices.len().saturating_sub(2))
        .sum();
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
    for mesh in meshes {
        let mut vmap = BTreeMap::new();
        for (&old_vid, &pos) in &mesh.vertices {
            let new_vid = VertexId(next_id);
            next_id += 1;
            vmap.insert(old_vid, new_vid);
            combined.vertices.insert(new_vid, pos);
        }
        vmaps.push(vmap);
    }

    for (mesh, vmap) in meshes.iter().zip(&vmaps) {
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

    for (mesh, vmap) in meshes.iter().zip(&vmaps) {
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

fn compile_boolean_op(args: &Map<String, Value>) -> Result<CompiledVerb> {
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
    let (commands, batched_single_pass) = if tool_count == 1 {
        let operand = tool_meshes.into_iter().next().unwrap();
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
    } else if let Some(combined) = merge_disjoint_meshes(&tool_meshes) {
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
        let cmds = tool_meshes
            .into_iter()
            .enumerate()
            .map(|(idx, mesh)| DocumentCommand::Operation {
                operation: Operation::BooleanSolid {
                    kind,
                    operand: Box::new(mesh),
                    operand_roles: BTreeMap::new(),
                },
                output_prefix: output_prefix.as_ref().map(|p| format!("{p}_{}", idx + 1)),
            })
            .collect();
        (cmds, false)
    };

    let mut extra = Map::new();
    extra.insert("operation".into(), json!(op_str));
    if let Some(tk) = single_tool_kind {
        extra.insert("tool_kind".into(), json!(tk));
    }
    extra.insert("tool_count".into(), json!(tool_count));
    extra.insert("batched_single_pass".into(), json!(batched_single_pass));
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
        other => {
            return Err(format!(
                "invalid transform_or_pattern mode {other:?}; expected translate, rotate, scale, mirror, linear_array, or radial_array"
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
    if !(1..=3).contains(&levels) {
        return Err("subdivide_or_smooth 'levels' must be in 1..=3".into());
    }
    let target = optional_str(args, "target")?;
    let output_prefix = optional_str(args, "output_prefix")?.map(str::to_owned);
    let base_prefix = output_prefix.as_deref().unwrap_or("_subdiv");

    let mut commands = Vec::with_capacity(levels as usize);
    let mut prev_prefix = String::new();

    for level in 0..levels {
        let is_last = level + 1 == levels;
        let pass_prefix = if is_last {
            output_prefix.clone()
        } else {
            Some(format!("{base_prefix}_l{}", level + 1))
        };

        if level == 0 {
            let cmd = match target {
                None | Some("all") | Some("$all") => {
                    let faces = resolve_target_faces(content, None)?;
                    DocumentCommand::Operation {
                        operation: Operation::Subdivide { faces },
                        output_prefix: pass_prefix.clone(),
                    }
                }
                Some(name) => DocumentCommand::ApplyToSelection {
                    name: ensure_dollar(name)?,
                    operation: SelectionOperation::Subdivide {},
                    output_prefix: pass_prefix.clone(),
                },
            };
            commands.push(cmd);
        } else {
            commands.push(DocumentCommand::ApplyToSelection {
                name: format!("${prev_prefix}.faces"),
                operation: SelectionOperation::Subdivide {},
                output_prefix: pass_prefix.clone(),
            });
        }

        if let Some(p) = pass_prefix {
            prev_prefix = p;
        }
    }

    let mut extra = Map::new();
    extra.insert("levels".into(), json!(levels));
    Ok(CompiledVerb {
        commands,
        extra_metadata: extra,
    })
}

/// Shared flat-verb compiler used by both the 13 top-level MCP modeling tools and `explore_variants` `steps`.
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
        "boolean_op" => compile_boolean_op(args),
        "sketch_extrude" => compile_sketch_extrude(args),
        "transform_or_pattern" => compile_transform_or_pattern(content, args),
        "subdivide_or_smooth" => compile_subdivide_or_smooth(content, args),
        other if cad::is_cad_tool(other) => cad::compile_cad_verb(content, other, args),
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
    let expected_revision =
        optional_u64(args, "expected_revision")?.unwrap_or_else(|| session.active_revision());
    session.guard(expected_revision)?;
    let request_id = optional_str(args, "request_id")?
        .map(str::to_owned)
        .unwrap_or_else(|| session.next_mcp_request_id(tool));

    let compiled = compile_verb(session.document.content(), tool, args)?;
    let req = if prepare_only {
        Request::Prepare {
            detail: ResponseDetail::Compact,
            request_id,
            expected_revision,
            commands: compiled.commands,
        }
    } else {
        Request::Apply {
            detail: ResponseDetail::Compact,
            request_id,
            expected_revision,
            commands: compiled.commands,
        }
    };

    let mut res = session.execute(req)?;
    if let Some(obj) = res.as_object_mut() {
        for (k, v) in compiled.extra_metadata {
            obj.entry(k).or_insert(v);
        }
    }
    Ok(ToolSuccess::Json(res))
}

#[inline(never)]
pub(crate) fn call(
    session: &mut Session,
    name: &str,
    args: &Map<String, Value>,
) -> Result<ToolSuccess> {
    match name {
        "select_geometry" => tool_select_geometry(session, args),
        "extrude_faces"
        | "inset_faces"
        | "bevel_edges"
        | "boolean_op"
        | "sketch_extrude"
        | "transform_or_pattern"
        | "subdivide_or_smooth" => execute_compiled_verb(session, name, args),
        other if cad::is_cad_tool(other) => execute_compiled_verb(session, other, args),
        other => Err(format!("unknown modeling tool {other:?}").into()),
    }
}
