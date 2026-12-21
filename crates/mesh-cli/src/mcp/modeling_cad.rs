//! Phase 4 flat CAD & organic modeling verbs (`revolve_profile`, `loft_sections`, `sweep_profile`, `shell_solid`, `plane_cut`).
use super::*;
use mesh_model::{
    LoftSection, Profile, ProfileShape,
    bishop_frame::{
        BishopSweepOptions, MAX_BISHOP_STATIONS, bridge_unmatched_loops, sweep_bishop_3d,
    },
    boolean::CutSide,
    game::GameOperation,
    nurbs::{NurbsCurve, NurbsSurface, coons_patch},
    quad_shell::QuadShellParams,
    shell_finish::{RimProfile, ShellParams},
    variable_shell::{ShellPlacement, VariableShellParams},
};
use std::borrow::Cow;

pub(super) fn is_cad_tool(name: &str) -> bool {
    matches!(
        name,
        "revolve_profile" | "loft_sections" | "sweep_profile" | "shell_solid" | "plane_cut"
    )
}

fn profile_shape_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "kind": {
                "type": "string",
                "enum": ["rectangle", "circle", "rounded_rectangle", "polygon", "slot", "regular_polygon"]
            },
            "center": { "type": "array", "items": { "type": "number" }, "minItems": 2, "maxItems": 2 },
            "size": { "type": "array", "items": { "type": "number" }, "minItems": 2, "maxItems": 2 },
            "width": { "type": "number" },
            "height": { "type": "number" },
            "length": { "type": "number" },
            "radius": { "type": "number" },
            "segments": { "type": "integer", "minimum": 1, "maximum": 64 },
            "sides": { "type": "integer", "minimum": 3, "maximum": 64 },
            "rotation_degrees": { "type": "number" },
            "points": {
                "type": "array",
                "items": { "type": "array", "items": { "type": "number" }, "minItems": 2, "maxItems": 2 },
                "minItems": 3
            }
        },
        "required": ["kind"],
        "additionalProperties": false
    })
}

pub(super) fn definitions() -> Vec<Value> {
    let shape_schema = profile_shape_schema();
    vec![
        tool_def(
            "revolve_profile",
            "Revolve an ordered 2D (radius, z) contour around the Z axis through axis_origin by angle_deg (default 360) into a solid of revolution. Start and end at r=0 for capped solids (vases/spindles), or keep all r>0 for annular/toroidal solids.",
            json!({
                "type": "object",
                "properties": {
                    "points": {
                        "type": "array",
                        "description": "Ordered [radius, z] contour points (>= 3 points, radius >= 0).",
                        "items": {
                            "type": "array",
                            "items": { "type": "number" },
                            "minItems": 2,
                            "maxItems": 2
                        },
                        "minItems": 3,
                        "maxItems": 64
                    },
                    "segments": {
                        "type": "integer",
                        "minimum": 3,
                        "maximum": 64,
                        "default": 32,
                        "description": "Revolution segments around the axis (3..=64, default 32)."
                    },
                    "angle_deg": {
                        "type": "number",
                        "exclusiveMinimum": 0.0,
                        "maximum": 360.0,
                        "default": 360.0,
                        "description": "Sweep angle in degrees (default 360.0 for closed revolution)."
                    },
                    "axis_origin": {
                        "type": "array",
                        "items": { "type": "number" },
                        "minItems": 3,
                        "maxItems": 3,
                        "default": [0.0, 0.0, 0.0],
                        "description": "3D origin point on the +Z revolution axis."
                    },
                    "output_prefix": { "type": "string" },
                    "prepare_only": { "type": "boolean", "default": false },
                    "expected_revision": { "type": "integer", "minimum": 0 },
                    "request_id": { "type": "string" }
                },
                "required": ["points"],
                "additionalProperties": false
            }),
            false,
        ),
        tool_def(
            "loft_sections",
            "Loft smoothly across 2..=32 ordered 2D cross-sections (mode='standard', default), OR build rational tensor-product NURBS surfaces (mode='nurbs_surface' with optional solid thickness), bilinear transfinite Coons patches (mode='coons_patch'), or arc-length minimum-twist unmatched-loop bridges (mode='bridge_unmatched').",
            json!({
                "type": "object",
                "properties": {
                    "mode": {
                        "type": "string",
                        "enum": ["standard", "nurbs_surface", "coons_patch", "bridge_unmatched"],
                        "default": "standard",
                        "description": "Surface lofting mode: 'standard' (2D sections), 'nurbs_surface' (rational B-spline surface), 'coons_patch' (4 boundary curves), or 'bridge_unmatched' (arbitrary 3D loops with differing vertex counts)."
                    },
                    "sections": {
                        "type": "array",
                        "minItems": 2,
                        "maxItems": 32,
                        "items": {
                            "type": "object",
                            "properties": {
                                "outer": shape_schema,
                                "origin": {
                                    "type": "array",
                                    "items": { "type": "number" },
                                    "minItems": 3,
                                    "maxItems": 3,
                                    "default": [0.0, 0.0, 0.0]
                                },
                                "normal": {
                                    "type": "array",
                                    "items": { "type": "number" },
                                    "minItems": 3,
                                    "maxItems": 3,
                                    "default": [0.0, 0.0, 1.0]
                                },
                                "rotation_deg": {
                                    "type": "number",
                                    "default": 0.0,
                                    "description": "In-plane rotation around section normal in degrees."
                                }
                            },
                            "required": ["outer"],
                            "additionalProperties": false
                        }
                    },
                    "control_grid": {
                        "type": "array",
                        "minItems": 2,
                        "description": "2D grid of 3D control points [[[x,y,z], ...], ...] for mode='nurbs_surface'.",
                        "items": {
                            "type": "array",
                            "minItems": 2,
                            "items": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3 }
                        }
                    },
                    "boundary_curves": {
                        "type": "object",
                        "description": "Four boundary control-point curves { u0, u1, v0, v1 } for mode='coons_patch'.",
                        "properties": {
                            "u0": { "type": "array", "minItems": 2, "items": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3 } },
                            "u1": { "type": "array", "minItems": 2, "items": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3 } },
                            "v0": { "type": "array", "minItems": 2, "items": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3 } },
                            "v1": { "type": "array", "minItems": 2, "items": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3 } }
                        },
                        "required": ["u0", "u1", "v0", "v1"],
                        "additionalProperties": false
                    },
                    "loop_a": {
                        "type": "array",
                        "minItems": 3,
                        "description": "First 3D closed vertex loop [[x,y,z], ...] for mode='bridge_unmatched'.",
                        "items": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3 }
                    },
                    "loop_b": {
                        "type": "array",
                        "minItems": 3,
                        "description": "Second 3D closed vertex loop [[x,y,z], ...] for mode='bridge_unmatched' (vertex count may differ from loop_a).",
                        "items": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3 }
                    },
                    "segments": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": 64,
                        "default": 1,
                        "description": "Axial bridge rings for mode='bridge_unmatched' (default 1)."
                    },
                    "u_steps": {
                        "type": "integer",
                        "minimum": 2,
                        "maximum": 128,
                        "default": 16,
                        "description": "U tessellation subdivisions for mode='nurbs_surface' or 'coons_patch'."
                    },
                    "v_steps": {
                        "type": "integer",
                        "minimum": 2,
                        "maximum": 128,
                        "default": 16,
                        "description": "V tessellation subdivisions for mode='nurbs_surface' or 'coons_patch'."
                    },
                    "degree_u": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": 5,
                        "description": "Optional U B-spline degree for mode='nurbs_surface' (defaults to min(3, nu - 1))."
                    },
                    "degree_v": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": 5,
                        "description": "Optional V B-spline degree for mode='nurbs_surface' (defaults to min(3, nv - 1))."
                    },
                    "thickness": {
                        "type": "number",
                        "exclusiveMinimum": 0.0,
                        "description": "Optional solid shell thickness for mode='nurbs_surface' (tessellates as watertight solid patch)."
                    },
                    "capped": {
                        "type": "boolean",
                        "default": true,
                        "description": "Keep start and end cap faces (true) or leave the lofted duct open-ended (false)."
                    },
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
            "sweep_profile",
            "Sweep a 2D cross-section profile along an open or closed 3D polyline path with automatic twist-free frame transport (mode='standard' <= 64 stations, or mode='bishop_3d' exact Rotation-Minimizing Bishop frames up to 1024 stations with scale/twist curves and inner-bend miter clamping).",
            json!({
                "type": "object",
                "properties": {
                    "mode": {
                        "type": "string",
                        "enum": ["standard", "bishop_3d"],
                        "default": "standard",
                        "description": "Sweep solver: 'standard' kernel sweep (<= 64 points) or 'bishop_3d' Rotation-Minimizing 3D frame sweep (<= 1024 points)."
                    },
                    "profile": shape_schema,
                    "path": {
                        "type": "array",
                        "minItems": 2,
                        "maxItems": MAX_BISHOP_STATIONS,
                        "description": "Ordered 3D polyline points [[x, y, z], ...] (2..=64 for standard; 2..=1024 for mode='bishop_3d').",
                        "items": {
                            "type": "array",
                            "items": { "type": "number" },
                            "minItems": 3,
                            "maxItems": 3
                        }
                    },
                    "closed": {
                        "type": "boolean",
                        "default": false,
                        "description": "Close the sweep into a seamless loop (requires >= 3 distinct path points)."
                    },
                    "capped": {
                        "type": "boolean",
                        "default": true,
                        "description": "Keep start and end caps on open sweeps (ignored when closed=true)."
                    },
                    "scale_curve": {
                        "type": "array",
                        "items": { "type": "number", "exclusiveMinimum": 0.0 },
                        "description": "Optional per-station positive profile scale multipliers for mode='bishop_3d'."
                    },
                    "twist_curve_rad": {
                        "type": "array",
                        "items": { "type": "number" },
                        "description": "Optional per-station extra twist angles in radians for mode='bishop_3d'."
                    },
                    "miter_clamp": {
                        "type": "boolean",
                        "default": true,
                        "description": "Automatically clamp profile radius on tight inner bends in mode='bishop_3d'."
                    },
                    "output_prefix": { "type": "string" },
                    "prepare_only": { "type": "boolean", "default": false },
                    "expected_revision": { "type": "integer", "minimum": 0 },
                    "request_id": { "type": "string" }
                },
                "required": ["profile", "path"],
                "additionalProperties": false
            }),
            false,
        ),
        tool_def(
            "shell_solid",
            "Hollow out a solid or thicken an open sheet to a uniform wall thickness, optionally removing open_faces (e.g. '$top') first in one atomic transaction.",
            json!({
                "type": "object",
                "properties": {
                    "thickness": {
                        "type": "number",
                        "exclusiveMinimum": 0.0,
                        "description": "Positive wall thickness."
                    },
                    "open_faces": {
                        "type": "string",
                        "description": "Optional face selection or output role name (e.g. '$top' or 'top') to delete before shelling, forming an open-top enclosure or cup."
                    },
                    "direction": {
                        "type": "string",
                        "enum": ["inward", "outward", "centered"],
                        "default": "inward",
                        "description": "Wall offset direction relative to the surface normals."
                    },
                    "output_prefix": { "type": "string" },
                    "prepare_only": { "type": "boolean", "default": false },
                    "expected_revision": { "type": "integer", "minimum": 0 },
                    "request_id": { "type": "string" }
                },
                "required": ["thickness"],
                "additionalProperties": false
            }),
            false,
        ),
        tool_def(
            "plane_cut",
            "Slice the active solid with an infinite plane (origin, normal), keeping either the negative or positive half-space and optionally capping the cut cross-section.",
            json!({
                "type": "object",
                "properties": {
                    "origin": {
                        "type": "array",
                        "items": { "type": "number" },
                        "minItems": 3,
                        "maxItems": 3,
                        "description": "3D point lying on the cutting plane."
                    },
                    "normal": {
                        "type": "array",
                        "items": { "type": "number" },
                        "minItems": 3,
                        "maxItems": 3,
                        "description": "Nonzero cutting plane normal vector."
                    },
                    "keep": {
                        "type": "string",
                        "enum": ["negative", "positive"],
                        "default": "negative",
                        "description": "Half-space to retain relative to normal ('negative' = behind normal, 'positive' = in front of normal)."
                    },
                    "cap": {
                        "type": "boolean",
                        "default": true,
                        "description": "Cap the cut opening into a watertight solid."
                    },
                    "cap_material": {
                        "type": "integer",
                        "minimum": 0,
                        "default": 0,
                        "description": "Material ID assigned to generated cap faces."
                    },
                    "output_prefix": { "type": "string" },
                    "prepare_only": { "type": "boolean", "default": false },
                    "expected_revision": { "type": "integer", "minimum": 0 },
                    "request_id": { "type": "string" }
                },
                "required": ["origin", "normal"],
                "additionalProperties": false
            }),
            false,
        ),
    ]
}

pub(super) fn compile_cad_verb(
    content: &Content,
    verb: &str,
    args: &Map<String, Value>,
) -> Result<CompiledVerb> {
    match verb {
        "revolve_profile" => compile_revolve_profile(args),
        "loft_sections" => compile_loft_sections(content, args),
        "sweep_profile" => compile_sweep_profile(content, args),
        "shell_solid" => compile_shell_solid(content, args),
        "plane_cut" => compile_plane_cut(args),
        other => Err(format!("unknown CAD modeling verb {other:?}").into()),
    }
}

fn compile_revolve_profile(args: &Map<String, Value>) -> Result<CompiledVerb> {
    let pts_val = args
        .get("points")
        .ok_or("revolve_profile requires 'points' array of [radius, z] pairs")?;
    let mut raw_pts: Vec<[f64; 2]> = serde_json::from_value(pts_val.clone())
        .map_err(|e| format!("revolve_profile 'points' invalid: {e}"))?;
    if raw_pts.len() >= 4 && raw_pts.first() == raw_pts.last() {
        raw_pts.pop();
    }
    if !(3..=64).contains(&raw_pts.len()) {
        return Err(format!(
            "revolve_profile requires 3..=64 contour points (got {})",
            raw_pts.len()
        )
        .into());
    }
    let mut pts_f32 = Vec::with_capacity(raw_pts.len());
    let mut has_positive_radius = false;
    for (idx, p) in raw_pts.iter().enumerate() {
        if !p[0].is_finite() || !p[1].is_finite() {
            return Err(format!("revolve_profile points[{idx}] must be finite").into());
        }
        if p[0] < 0.0 {
            return Err(format!(
                "revolve_profile points[{idx}] radius must be >= 0.0 (got {})",
                p[0]
            )
            .into());
        }
        if p[0] > 0.0 {
            has_positive_radius = true;
        }
        let q = [p[0] as f32, p[1] as f32];
        if !q[0].is_finite() || !q[1].is_finite() {
            return Err(format!("revolve_profile points[{idx}] exceeds finite f32 range").into());
        }
        pts_f32.push(q);
    }
    if !has_positive_radius {
        return Err("revolve_profile requires at least one point with radius > 0.0".into());
    }

    let segments = optional_u32(args, "segments")?.unwrap_or(32);
    if !(3..=64).contains(&segments) {
        return Err("revolve_profile 'segments' must be in 3..=64".into());
    }
    let angle_deg = optional_f64(args, "angle_deg")?.unwrap_or(360.0);
    if angle_deg <= 0.0 || angle_deg > 360.0 {
        return Err("revolve_profile 'angle_deg' must be in (0, 360]".into());
    }
    let angle_f32 = angle_deg as f32;
    if !angle_f32.is_finite()
        || angle_f32 <= 0.0
        || angle_f32 > 360.0
        || angle_f32 / (segments as f32) >= 180.0
    {
        return Err(
            "revolve_profile angular step (angle_deg / segments) must be below 180 degrees".into(),
        );
    }

    let axis_origin = optional_vec3_f64(args, "axis_origin")?.unwrap_or([0.0, 0.0, 0.0]);
    let axis_origin_f32 = to_f32_vec3(axis_origin, "revolve_profile axis_origin")?;
    let output_prefix = optional_str(args, "output_prefix")?.map(str::to_owned);
    let profile_prefix = match &output_prefix {
        Some(p) => format!("{p}_profile"),
        None => "_revolve_profile".to_owned(),
    };
    let profile_faces_ref = format!("${profile_prefix}.faces");

    let profile = Profile {
        outer: ProfileShape::Polygon {
            points: pts_f32.clone(),
        },
        holes: Vec::new(),
    };

    // Map XY profile (r, z, 0) into XZ plane at axis_origin: (ox + r, oy, oz + z).
    // Determinant = +1 (exact +90 deg rotation around X).
    let xy_to_xz: [[f32; 3]; 3] = [[1.0, 0.0, 0.0], [0.0, 0.0, -1.0], [0.0, 1.0, 0.0]];

    let commands = vec![
        DocumentCommand::Operation {
            operation: Operation::AppendProfile { profile },
            output_prefix: Some(profile_prefix),
        },
        DocumentCommand::ApplyToTarget {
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
                max_count: 64,
            },
            operation: SelectionOperation::Transform {
                matrix: xy_to_xz,
                offset: axis_origin_f32,
            },
            output_prefix: None,
        },
        DocumentCommand::ApplyToSelection {
            name: profile_faces_ref,
            operation: SelectionOperation::Revolve {
                axis_origin: axis_origin_f32,
                axis_direction: [0.0, 0.0, 1.0],
                angle_degrees: angle_f32,
                segments,
            },
            output_prefix,
        },
    ];

    let mut extra = Map::new();
    extra.insert("segments".into(), json!(segments));
    extra.insert("angle_deg".into(), json!(angle_deg));
    extra.insert("point_count".into(), json!(pts_f32.len()));
    Ok(CompiledVerb {
        commands,
        extra_metadata: extra,
    })
}

fn shape_corner_count(shape: &ProfileShape) -> usize {
    match shape {
        ProfileShape::Rectangle { .. } => 4,
        ProfileShape::Circle { segments, .. } => *segments as usize,
        ProfileShape::RoundedRectangle { segments, .. } => 4 * (*segments as usize + 1),
        ProfileShape::Slot { segments, .. } => 2 * (*segments as usize + 1),
        ProfileShape::RegularPolygon { sides, .. } => *sides as usize,
        ProfileShape::Polygon { points } => points.len(),
        ProfileShape::Superellipse { segments, .. } => *segments as usize,
    }
}

fn extract_shape_loop_f64(shape: &ProfileShape) -> Result<Vec<[f64; 2]>> {
    let (_plan, scratch) = mesh_model::plan_and_evaluate(
        &PolyMesh::default(),
        &Operation::AppendProfile {
            profile: Profile {
                outer: shape.clone(),
                holes: Vec::new(),
            },
        },
    )?;
    let face = scratch
        .faces
        .values()
        .next()
        .ok_or("failed to evaluate section profile")?;
    let pts = face
        .vertices
        .iter()
        .map(|vid| {
            let p = scratch.vertices[vid];
            [f64::from(p[0]), f64::from(p[1])]
        })
        .collect();
    Ok(pts)
}

fn resample_ccw_loop(pts: &[[f64; 2]], target: usize) -> Result<Vec<[f32; 2]>> {
    let n = pts.len();
    if target < n || !(3..=64).contains(&target) {
        return Err(format!("cannot resample {n}-point loop to {target} points").into());
    }
    let extra_needed = target - n;
    let lengths: Vec<f64> = (0..n)
        .map(|i| {
            let a = pts[i];
            let b = pts[(i + 1) % n];
            (b[0] - a[0]).hypot(b[1] - a[1])
        })
        .collect();
    let total_len: f64 = lengths.iter().sum();
    if !total_len.is_finite() || total_len <= 1e-12 {
        return Err("degenerate zero-perimeter loft section".into());
    }

    // Hamilton / largest-remainder apportionment of extra vertices proportional to edge length.
    let mut additions = vec![0usize; n];
    let mut remainders: Vec<(usize, f64)> = Vec::with_capacity(n);
    let mut assigned = 0usize;
    for (i, &len) in lengths.iter().enumerate() {
        let exact = (extra_needed as f64) * (len / total_len);
        let floor = exact.floor() as usize;
        additions[i] = floor;
        assigned += floor;
        remainders.push((i, exact - (floor as f64)));
    }
    remainders.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    for &(idx, _) in remainders
        .iter()
        .take(extra_needed.saturating_sub(assigned))
    {
        additions[idx] += 1;
    }

    let mut dense = Vec::with_capacity(target);
    for i in 0..n {
        let a = pts[i];
        let b = pts[(i + 1) % n];
        let steps = additions[i] + 1;
        for s in 0..steps {
            let t = (s as f64) / (steps as f64);
            dense.push([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]);
        }
    }

    // Rotate so index 0 is closest to +X direction (angle 0) to prevent twist against circles/polygons.
    let cx: f64 = dense.iter().map(|p| p[0]).sum::<f64>() / (dense.len() as f64);
    let cy: f64 = dense.iter().map(|p| p[1]).sum::<f64>() / (dense.len() as f64);
    let start_idx = dense
        .iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| {
            let ang_a = (a[1] - cy).atan2(a[0] - cx).abs();
            let ang_b = (b[1] - cy).atan2(b[0] - cx).abs();
            ang_a.total_cmp(&ang_b)
        })
        .map_or(0, |(idx, _)| idx);
    dense.rotate_left(start_idx);

    let mut out = Vec::with_capacity(target);
    for p in dense {
        let q = [p[0] as f32, p[1] as f32];
        if !q[0].is_finite() || !q[1].is_finite() {
            return Err("resampled loft section vertex exceeds finite f32 range".into());
        }
        out.push(q);
    }
    Ok(out)
}

fn compile_loft_sections(content: &Content, args: &Map<String, Value>) -> Result<CompiledVerb> {
    let mode = optional_str(args, "mode")?.unwrap_or("standard");
    let output_prefix = optional_str(args, "output_prefix")?.map(str::to_owned);
    let replace = content.mesh.faces.is_empty();

    if mode != "standard" {
        match mode {
            "nurbs_surface" => {
                let grid_val = args
                    .get("control_grid")
                    .ok_or("loft_sections(mode='nurbs_surface') requires 'control_grid'")?;
                let control_grid: Vec<Vec<[f64; 3]>> = serde_json::from_value(grid_val.clone())
                    .map_err(|e| format!("loft_sections 'control_grid' invalid: {e}"))?;
                let nu = control_grid.len();
                let nv = control_grid.first().map_or(0, Vec::len);
                if nu < 2 || nv < 2 {
                    return Err(
                        "loft_sections(mode='nurbs_surface') control_grid must be at least 2x2"
                            .into(),
                    );
                }
                let degree_u = optional_u32(args, "degree_u")?
                    .map(|d| d as usize)
                    .unwrap_or_else(|| 3.min(nu - 1));
                let degree_v = optional_u32(args, "degree_v")?
                    .map(|d| d as usize)
                    .unwrap_or_else(|| 3.min(nv - 1));
                let u_steps = optional_u32(args, "u_steps")?.unwrap_or(16) as usize;
                let v_steps = optional_u32(args, "v_steps")?.unwrap_or(16) as usize;
                let surf = NurbsSurface::clamped_uniform(degree_u, degree_v, control_grid, None)?;
                let mesh = if let Some(thick_f64) = optional_f64(args, "thickness")? {
                    if thick_f64 <= 0.0 || !(thick_f64 as f32).is_finite() {
                        return Err(
                            "loft_sections(mode='nurbs_surface') 'thickness' must be positive"
                                .into(),
                        );
                    }
                    surf.tessellate_solid_patch(u_steps, v_steps, thick_f64 as f32)?
                } else {
                    surf.tessellate(u_steps, v_steps)?
                };
                let mut extra = Map::new();
                extra.insert("mode".into(), json!("nurbs_surface"));
                extra.insert("degree_u".into(), json!(degree_u));
                extra.insert("degree_v".into(), json!(degree_v));
                extra.insert("u_steps".into(), json!(u_steps));
                extra.insert("v_steps".into(), json!(v_steps));
                return Ok(CompiledVerb {
                    commands: vec![DocumentCommand::Operation {
                        operation: Operation::Game(GameOperation::LoadMesh {
                            mesh: Box::new(mesh),
                            replace,
                            allow_self_intersections: false,
                        }),
                        output_prefix,
                    }],
                    extra_metadata: extra,
                });
            }
            "coons_patch" => {
                let bc = args
                    .get("boundary_curves")
                    .and_then(Value::as_object)
                    .ok_or("loft_sections(mode='coons_patch') requires 'boundary_curves' ({ u0, u1, v0, v1 })")?;
                let parse_curve = |key: &str| -> Result<NurbsCurve> {
                    let pts: Vec<[f64; 3]> = serde_json::from_value(
                        bc.get(key)
                            .ok_or_else(|| format!("coons_patch missing boundary_curves.{key}"))?
                            .clone(),
                    )
                    .map_err(|e| format!("coons_patch boundary_curves.{key} invalid: {e}"))?;
                    if pts.len() < 2 {
                        return Err(format!(
                            "coons_patch boundary_curves.{key} requires >= 2 control points"
                        )
                        .into());
                    }
                    let deg = 3.min(pts.len() - 1);
                    Ok(NurbsCurve::clamped_uniform(deg, pts, None)?)
                };
                let c_u0 = parse_curve("u0")?;
                let c_u1 = parse_curve("u1")?;
                let c_v0 = parse_curve("v0")?;
                let c_v1 = parse_curve("v1")?;
                let u_steps = optional_u32(args, "u_steps")?.unwrap_or(16) as usize;
                let v_steps = optional_u32(args, "v_steps")?.unwrap_or(16) as usize;
                let mesh = coons_patch(&c_u0, &c_u1, &c_v0, &c_v1, u_steps, v_steps)?;
                let mut extra = Map::new();
                extra.insert("mode".into(), json!("coons_patch"));
                extra.insert("u_steps".into(), json!(u_steps));
                extra.insert("v_steps".into(), json!(v_steps));
                return Ok(CompiledVerb {
                    commands: vec![DocumentCommand::Operation {
                        operation: Operation::Game(GameOperation::LoadMesh {
                            mesh: Box::new(mesh),
                            replace,
                            allow_self_intersections: false,
                        }),
                        output_prefix,
                    }],
                    extra_metadata: extra,
                });
            }
            "bridge_unmatched" => {
                let parse_loop = |key: &str| -> Result<Vec<[f32; 3]>> {
                    let raw: Vec<[f64; 3]> = serde_json::from_value(
                        args.get(key)
                            .ok_or_else(|| {
                                format!("loft_sections(mode='bridge_unmatched') requires '{key}'")
                            })?
                            .clone(),
                    )
                    .map_err(|e| format!("loft_sections '{key}' invalid: {e}"))?;
                    raw.into_iter()
                        .map(|p| to_f32_vec3(p, key))
                        .collect::<Result<Vec<_>>>()
                };
                let loop_a = parse_loop("loop_a")?;
                let loop_b = parse_loop("loop_b")?;
                let segments = optional_u32(args, "segments")?.unwrap_or(1);
                let mesh = bridge_unmatched_loops(&loop_a, &loop_b, segments)?;
                let mut extra = Map::new();
                extra.insert("mode".into(), json!("bridge_unmatched"));
                extra.insert("loop_a_vertices".into(), json!(loop_a.len()));
                extra.insert("loop_b_vertices".into(), json!(loop_b.len()));
                extra.insert("segments".into(), json!(segments));
                return Ok(CompiledVerb {
                    commands: vec![DocumentCommand::Operation {
                        operation: Operation::Game(GameOperation::LoadMesh {
                            mesh: Box::new(mesh),
                            replace,
                            allow_self_intersections: false,
                        }),
                        output_prefix,
                    }],
                    extra_metadata: extra,
                });
            }
            other => {
                return Err(format!(
                    "invalid loft_sections mode {other:?}; expected \"standard\", \"nurbs_surface\", \"coons_patch\", or \"bridge_unmatched\""
                )
                .into());
            }
        }
    }

    let raw_sections = args
        .get("sections")
        .and_then(Value::as_array)
        .ok_or("loft_sections requires a 'sections' array of 2..=32 section objects")?;
    if !(2..=32).contains(&raw_sections.len()) {
        return Err(format!(
            "loft_sections requires 2..=32 sections (got {})",
            raw_sections.len()
        )
        .into());
    }

    struct RawLoftSection {
        shape: ProfileShape,
        origin: [f32; 3],
        axis_u: [f32; 3],
        axis_v: [f32; 3],
    }

    let mut parsed = Vec::with_capacity(raw_sections.len());
    for (idx, item) in raw_sections.iter().enumerate() {
        let obj = item
            .as_object()
            .ok_or_else(|| format!("sections[{idx}] must be an object"))?;
        let outer_obj = obj
            .get("outer")
            .and_then(Value::as_object)
            .ok_or_else(|| format!("sections[{idx}] requires an 'outer' profile object"))?;
        let shape = parse_profile_shape(outer_obj)?;
        let origin = optional_vec3_f64(obj, "origin")?.unwrap_or([0.0, 0.0, 0.0]);
        let normal = optional_vec3_f64(obj, "normal")?.unwrap_or([0.0, 0.0, 1.0]);
        let rotation_deg = optional_f64(obj, "rotation_deg")?.unwrap_or(0.0);

        let base_rot = z_to_normal_matrix_f64(normal)?;
        let frame = if rotation_deg != 0.0 {
            let (s, c) = sin_cos_degrees(rotation_deg);
            let rz = [[c, -s, 0.0], [s, c, 0.0], [0.0, 0.0, 1.0]];
            mat_mul(base_rot, rz)
        } else {
            base_rot
        };
        let axis_u = to_f32_vec3(
            [frame[0][0], frame[1][0], frame[2][0]],
            "loft section axis_u",
        )?;
        let axis_v = to_f32_vec3(
            [frame[0][1], frame[1][1], frame[2][1]],
            "loft section axis_v",
        )?;
        let origin_f32 = to_f32_vec3(origin, "loft section origin")?;

        parsed.push(RawLoftSection {
            shape,
            origin: origin_f32,
            axis_u,
            axis_v,
        });
    }

    // Harmonize outer loop vertex counts when sections mix different profile shapes.
    let counts: Vec<usize> = parsed
        .iter()
        .map(|s| shape_corner_count(&s.shape))
        .collect();
    let max_count = counts.iter().copied().max().unwrap_or(0);
    let min_count = counts.iter().copied().min().unwrap_or(0);
    let resampled = max_count != min_count;
    if resampled {
        if max_count > 64 {
            return Err("loft_sections cannot resample above 64 corners per section".into());
        }
        for (sec, &cnt) in parsed.iter_mut().zip(&counts) {
            if cnt < max_count {
                let pts = extract_shape_loop_f64(&sec.shape)?;
                let dense = resample_ccw_loop(&pts, max_count)?;
                sec.shape = ProfileShape::Polygon { points: dense };
            }
        }
    }

    let sections: Vec<LoftSection> = parsed
        .into_iter()
        .map(|sec| LoftSection {
            profile: Profile {
                outer: sec.shape,
                holes: Vec::new(),
            },
            origin: sec.origin,
            axis_u: sec.axis_u,
            axis_v: sec.axis_v,
            seam_offsets: Vec::new(),
        })
        .collect();

    let capped = optional_bool(args, "capped", true)?;
    let output_prefix = optional_str(args, "output_prefix")?.map(str::to_owned);
    let section_count = sections.len();

    let commands = if capped {
        vec![DocumentCommand::Operation {
            operation: Operation::Loft {
                sections,
                material: 0,
            },
            output_prefix,
        }]
    } else {
        let loft_prefix = output_prefix.unwrap_or_else(|| "_loft".to_owned());
        vec![
            DocumentCommand::Operation {
                operation: Operation::Loft {
                    sections,
                    material: 0,
                },
                output_prefix: Some(loft_prefix.clone()),
            },
            DocumentCommand::ApplyToSelection {
                name: format!("${loft_prefix}.start_cap"),
                operation: SelectionOperation::DeleteFaces {},
                output_prefix: None,
            },
            DocumentCommand::ApplyToSelection {
                name: format!("${loft_prefix}.end_cap"),
                operation: SelectionOperation::DeleteFaces {},
                output_prefix: None,
            },
        ]
    };

    let mut extra = Map::new();
    extra.insert("section_count".into(), json!(section_count));
    extra.insert("capped".into(), json!(capped));
    extra.insert("corner_count".into(), json!(max_count));
    if resampled {
        extra.insert("resampled_sections".into(), json!(true));
    }
    Ok(CompiledVerb {
        commands,
        extra_metadata: extra,
    })
}

fn auto_sweep_initial_up(path: &[[f32; 3]], closed: bool) -> Result<[f32; 3]> {
    let sub_f64 = |a: [f32; 3], b: [f32; 3]| {
        [
            f64::from(a[0]) - f64::from(b[0]),
            f64::from(a[1]) - f64::from(b[1]),
            f64::from(a[2]) - f64::from(b[2]),
        ]
    };
    let d0 = normalize_f64(sub_f64(path[1], path[0]), "sweep initial segment")?;
    let tangent = if closed {
        let d_last = normalize_f64(
            sub_f64(path[0], *path.last().unwrap()),
            "sweep closing segment",
        )?;
        normalize_f64(
            [d0[0] + d_last[0], d0[1] + d_last[1], d0[2] + d_last[2]],
            "sweep initial tangent",
        )?
    } else {
        d0
    };
    for candidate in [[0.0f64, 0.0, 1.0], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0]] {
        let dot = tangent[0] * candidate[0] + tangent[1] * candidate[1] + tangent[2] * candidate[2];
        if dot.abs() < 0.9 {
            return Ok([
                candidate[0] as f32,
                candidate[1] as f32,
                candidate[2] as f32,
            ]);
        }
    }
    Ok([0.0, 0.0, 1.0])
}

fn compile_sweep_profile(content: &Content, args: &Map<String, Value>) -> Result<CompiledVerb> {
    let mode = optional_str(args, "mode")?.unwrap_or("standard");
    let profile_obj = args
        .get("profile")
        .and_then(Value::as_object)
        .ok_or("sweep_profile requires a 'profile' object")?;
    let outer = parse_profile_shape(profile_obj)?;

    let path_val = args
        .get("path")
        .ok_or("sweep_profile requires a 'path' array of [x, y, z] points")?;
    let mut raw_path: Vec<[f64; 3]> = serde_json::from_value(path_val.clone())
        .map_err(|e| format!("sweep_profile 'path' invalid: {e}"))?;
    let closed = optional_bool(args, "closed", false)?;
    let capped = optional_bool(args, "capped", true)?;

    if closed && raw_path.len() >= 4 && raw_path.first() == raw_path.last() {
        raw_path.pop();
    }
    let min_pts = if closed { 3 } else { 2 };
    let max_pts = match mode {
        "standard" => 64,
        "bishop_3d" => MAX_BISHOP_STATIONS,
        other => {
            return Err(format!(
                "invalid sweep_profile mode {other:?}; expected \"standard\" or \"bishop_3d\""
            )
            .into());
        }
    };
    if !(min_pts..=max_pts).contains(&raw_path.len()) {
        return Err(format!(
            "sweep_profile(mode='{mode}') requires {min_pts}..={max_pts} path points for {} sweep (got {})",
            if closed { "closed" } else { "open" },
            raw_path.len()
        )
        .into());
    }
    let mut path_f32 = Vec::with_capacity(raw_path.len());
    for (idx, p) in raw_path.into_iter().enumerate() {
        if p.iter().any(|x| !x.is_finite()) {
            return Err(format!("sweep_profile path[{idx}] must contain finite numbers").into());
        }
        path_f32.push(to_f32_vec3(p, "sweep_profile path point")?);
    }
    let output_prefix = optional_str(args, "output_prefix")?.map(str::to_owned);
    let path_len = path_f32.len();

    if mode == "bishop_3d" {
        let loop_f64 = extract_shape_loop_f64(&outer)?;
        let profile_2d: Vec<[f32; 2]> = loop_f64
            .into_iter()
            .map(|p| [p[0] as f32, p[1] as f32])
            .collect();
        let scale_curve: Vec<f32> =
            if let Some(v) = args.get("scale_curve").filter(|v| !v.is_null()) {
                serde_json::from_value(v.clone())
                    .map_err(|e| format!("sweep_profile 'scale_curve' invalid: {e}"))?
            } else {
                Vec::new()
            };
        let twist_curve_rad: Vec<f32> =
            if let Some(v) = args.get("twist_curve_rad").filter(|v| !v.is_null()) {
                serde_json::from_value(v.clone())
                    .map_err(|e| format!("sweep_profile 'twist_curve_rad' invalid: {e}"))?
            } else {
                Vec::new()
            };
        let miter_clamp = optional_bool(args, "miter_clamp", true)?;
        let initial_up = auto_sweep_initial_up(&path_f32, closed).ok();
        let opts = BishopSweepOptions {
            closed_path: closed,
            capped: !closed && capped,
            initial_up,
            scale_curve,
            twist_curve_rad,
            miter_clamp,
            material: 0,
        };
        let swept = sweep_bishop_3d(&profile_2d, &path_f32, &opts)?;
        let replace = content.mesh.faces.is_empty();
        let mut extra = Map::new();
        extra.insert("mode".into(), json!("bishop_3d"));
        extra.insert("path_points".into(), json!(path_len));
        extra.insert("closed".into(), json!(closed));
        extra.insert("capped".into(), json!(!closed && capped));
        return Ok(CompiledVerb {
            commands: vec![DocumentCommand::Operation {
                operation: Operation::Game(GameOperation::LoadMesh {
                    mesh: Box::new(swept),
                    replace,
                    allow_self_intersections: false,
                }),
                output_prefix,
            }],
            extra_metadata: extra,
        });
    }

    let profile = Profile {
        outer,
        holes: Vec::new(),
    };
    let initial_up = auto_sweep_initial_up(&path_f32, closed)?;

    let commands = if closed {
        vec![DocumentCommand::Operation {
            operation: Operation::ClosedCurveSweep {
                profile,
                path: path_f32,
                initial_up,
                twist_degrees: 0.0,
                material: 0,
            },
            output_prefix,
        }]
    } else if capped {
        vec![DocumentCommand::Operation {
            operation: Operation::OpenPathSweep {
                profile,
                path: path_f32,
                initial_up,
                twist_degrees: 0.0,
                start_tangent: None,
                end_tangent: None,
                station_tangents: None,
                material: 0,
            },
            output_prefix,
        }]
    } else {
        let sweep_prefix = output_prefix.unwrap_or_else(|| "_sweep".to_owned());
        vec![
            DocumentCommand::Operation {
                operation: Operation::OpenPathSweep {
                    profile,
                    path: path_f32,
                    initial_up,
                    twist_degrees: 0.0,
                    start_tangent: None,
                    end_tangent: None,
                    station_tangents: None,
                    material: 0,
                },
                output_prefix: Some(sweep_prefix.clone()),
            },
            DocumentCommand::ApplyToSelection {
                name: format!("${sweep_prefix}.start_cap"),
                operation: SelectionOperation::DeleteFaces {},
                output_prefix: None,
            },
            DocumentCommand::ApplyToSelection {
                name: format!("${sweep_prefix}.end_cap"),
                operation: SelectionOperation::DeleteFaces {},
                output_prefix: None,
            },
        ]
    };

    let mut extra = Map::new();
    extra.insert("path_points".into(), json!(path_len));
    extra.insert("closed".into(), json!(closed));
    extra.insert("capped".into(), json!(!closed && capped));
    Ok(CompiledVerb {
        commands,
        extra_metadata: extra,
    })
}

fn compile_shell_solid(content: &Content, args: &Map<String, Value>) -> Result<CompiledVerb> {
    let thickness = require_f64(args, "thickness")?;
    if thickness <= 0.0 {
        return Err("shell_solid 'thickness' must be positive".into());
    }
    let thickness_f32 = thickness as f32;
    if !thickness_f32.is_finite() || thickness_f32 <= 0.0 {
        return Err("shell_solid 'thickness' must be finite positive f32".into());
    }

    let direction_str = optional_str(args, "direction")?.unwrap_or("inward");
    let placement = match direction_str {
        "inward" => ShellPlacement::Inward,
        "outward" => ShellPlacement::Outward,
        "centered" => ShellPlacement::Centered,
        other => {
            return Err(format!(
                "invalid shell_solid direction {other:?}; expected inward, outward, or centered"
            )
            .into());
        }
    };

    let open_faces_opt = optional_str(args, "open_faces")?;
    let output_prefix = optional_str(args, "output_prefix")?.map(str::to_owned);

    let (open_faces_ref, removed_faces) = if let Some(name) = open_faces_opt {
        let dollar = ensure_dollar(name)?;
        let resolved = content.resolve_faces(&dollar)?;
        if resolved.is_empty() {
            return Err(format!("shell_solid open_faces {name:?} resolved zero faces").into());
        }
        (Some(dollar), resolved)
    } else {
        (None, Vec::new())
    };

    let removed_set: BTreeSet<FaceId> = removed_faces.iter().copied().collect();
    let remaining_faces: Vec<FaceId> = content
        .mesh
        .faces
        .keys()
        .copied()
        .filter(|fid| !removed_set.contains(fid))
        .collect();
    if remaining_faces.is_empty() {
        return Err("shell_solid requires at least one remaining face to shell".into());
    }

    let working_mesh: Cow<'_, PolyMesh> = if removed_faces.is_empty() {
        Cow::Borrowed(&content.mesh)
    } else {
        let (_del_plan, deleted) = mesh_model::plan_and_evaluate(
            &content.mesh,
            &Operation::DeleteFaces {
                faces: removed_faces.clone(),
            },
        )?;
        Cow::Owned(deleted)
    };

    let all_quads = remaining_faces.iter().all(|fid| {
        working_mesh
            .faces
            .get(fid)
            .is_some_and(|f| f.vertices.len() == 4 && f.hole_starts.is_empty())
    });
    let any_holes = remaining_faces.iter().any(|fid| {
        working_mesh
            .faces
            .get(fid)
            .is_some_and(|f| !f.hole_starts.is_empty())
    });

    let mut candidates: Vec<(Operation, &'static str)> = Vec::new();
    if all_quads && remaining_faces.len() <= 1024 {
        candidates.push((
            Operation::QuadShell {
                faces: remaining_faces.clone(),
                params: QuadShellParams {
                    thickness: thickness_f32,
                    placement,
                    weights: Vec::new(),
                },
            },
            "quad_shell",
        ));
    }
    if placement == ShellPlacement::Inward {
        if any_holes {
            candidates.push((
                Operation::ShellHoledSheet {
                    faces: remaining_faces.clone(),
                    params: ShellParams {
                        thickness: thickness_f32,
                        material: 0,
                        rim: RimProfile::Straight,
                    },
                },
                "shell_holed_sheet",
            ));
        } else {
            candidates.push((
                Operation::ShellFinish {
                    faces: remaining_faces.clone(),
                    params: ShellParams {
                        thickness: thickness_f32,
                        material: 0,
                        rim: RimProfile::Straight,
                    },
                },
                "shell_finish",
            ));
        }
    }
    if remaining_faces.len() <= 1024 {
        candidates.push((
            Operation::VariableShell {
                faces: remaining_faces.clone(),
                params: VariableShellParams {
                    thickness: thickness_f32,
                    placement,
                    weights: Vec::new(),
                },
            },
            "variable_shell",
        ));
    }
    if candidates.is_empty() {
        candidates.push((
            Operation::ShellFinish {
                faces: remaining_faces,
                params: ShellParams {
                    thickness: thickness_f32,
                    material: 0,
                    rim: RimProfile::Straight,
                },
            },
            "shell_finish",
        ));
    }

    let mut chosen = None;
    for (op, name) in &candidates {
        if mesh_model::plan(working_mesh.as_ref(), op).is_ok() {
            chosen = Some((op.clone(), *name));
            break;
        }
    }
    let (shell_op, kernel_op) = chosen.unwrap_or_else(|| candidates.remove(0));

    let mut commands = Vec::with_capacity(if open_faces_ref.is_some() { 2 } else { 1 });
    if let Some(name) = open_faces_ref {
        commands.push(DocumentCommand::ApplyToSelection {
            name,
            operation: SelectionOperation::DeleteFaces {},
            output_prefix: None,
        });
    }
    commands.push(DocumentCommand::Operation {
        operation: shell_op,
        output_prefix,
    });

    let mut extra = Map::new();
    extra.insert("kernel_op".into(), json!(kernel_op));
    extra.insert("thickness".into(), json!(thickness_f32));
    extra.insert("direction".into(), json!(direction_str));
    extra.insert("removed_face_count".into(), json!(removed_set.len()));
    Ok(CompiledVerb {
        commands,
        extra_metadata: extra,
    })
}

fn compile_plane_cut(args: &Map<String, Value>) -> Result<CompiledVerb> {
    let origin = parse_vec3_f64(args, "origin")?;
    if origin.iter().any(|x| !x.is_finite()) {
        return Err("plane_cut 'origin' must contain finite numbers".into());
    }
    let normal = parse_vec3_f64(args, "normal")?;
    let unit_normal = normalize_f64(normal, "plane_cut normal")?;

    let origin_f32 = to_f32_vec3(origin, "plane_cut origin")?;
    let mut normal_f32 = to_f32_vec3(normal, "plane_cut normal")?;
    if normal_f32 == [0.0, 0.0, 0.0] {
        normal_f32 = to_f32_vec3(unit_normal, "plane_cut normal")?;
    }

    let keep_str = optional_str(args, "keep")?.unwrap_or("negative");
    let keep = match keep_str {
        "negative" => CutSide::Negative,
        "positive" => CutSide::Positive,
        other => {
            return Err(format!(
                "invalid plane_cut keep {other:?}; expected \"negative\" or \"positive\""
            )
            .into());
        }
    };
    let cap = optional_bool(args, "cap", true)?;
    let cap_material = optional_u32(args, "cap_material")?.unwrap_or(0);
    let output_prefix = optional_str(args, "output_prefix")?.map(str::to_owned);

    let mut extra = Map::new();
    extra.insert("keep".into(), json!(keep_str));
    extra.insert("cap".into(), json!(cap));
    extra.insert("cap_material".into(), json!(cap_material));
    Ok(CompiledVerb {
        commands: vec![DocumentCommand::Operation {
            operation: Operation::PlaneCut {
                origin: origin_f32,
                normal: normal_f32,
                keep,
                cap,
                cap_material,
                separation: 0.0,
            },
            output_prefix,
        }],
        extra_metadata: extra,
    })
}
