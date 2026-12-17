//! Phase 13 flat sculpting & ARAP reshaping MCP verbs
//! (`sculpt_stroke`, `sculpt_noise`, `reshape_arap`).
use super::*;
use mesh_document::Selection;
use mesh_model::{
    arap_deform,
    game::{
        Edit as GameEdit, GameOperation, SculptBrushKind, SculptFalloff, SculptNoiseKind,
        SculptSymmetry,
    },
    queries::{BoundsMode, Query},
};

const MAX_STROKE_POINTS: usize = 64;

pub(super) fn is_sculpt_tool(name: &str) -> bool {
    matches!(name, "sculpt_stroke" | "sculpt_noise" | "reshape_arap")
}

fn arap_region_schema(description: &str) -> Value {
    json!({
        "type": "object",
        "description": description,
        "properties": {
            "kind": {
                "type": "string",
                "enum": ["half_space", "sphere", "selection"],
                "description": "Region selector: 'half_space' (dot(p - origin, normal) >= 0), 'sphere' (||p - center|| <= radius), or 'selection' (named target/role)."
            },
            "origin": {
                "type": "array",
                "items": { "type": "number" },
                "minItems": 3,
                "maxItems": 3,
                "description": "Plane origin [x, y, z] for kind='half_space'."
            },
            "normal": {
                "type": "array",
                "items": { "type": "number" },
                "minItems": 3,
                "maxItems": 3,
                "description": "Plane normal [x, y, z] for kind='half_space' (selects vertices where dot(p - origin, normal) >= 0)."
            },
            "center": {
                "type": "array",
                "items": { "type": "number" },
                "minItems": 3,
                "maxItems": 3,
                "description": "Sphere center [x, y, z] for kind='sphere'."
            },
            "radius": {
                "type": "number",
                "exclusiveMinimum": 0.0,
                "description": "Positive sphere radius for kind='sphere'."
            },
            "target": {
                "type": "string",
                "description": "Named selection or output role (e.g. '$top') for kind='selection'."
            }
        },
        "required": ["kind"],
        "additionalProperties": false
    })
}

pub(super) fn definitions() -> Vec<Value> {
    vec![
        tool_def(
            "sculpt_stroke",
            "Apply an organic 3D sculpting brush stroke (inflate, deflate, grab, crease, pinch, flatten, or smooth) along 1..=64 3D points with falloff and optional mirror symmetry, automatically triangulating affected n-gons or holed faces in one atomic transaction.",
            json!({
                "type": "object",
                "properties": {
                    "brush": {
                        "type": "string",
                        "enum": ["inflate", "deflate", "grab", "crease", "pinch", "flatten", "smooth"],
                        "description": "Sculpting brush behavior."
                    },
                    "stroke": {
                        "type": "array",
                        "minItems": 1,
                        "maxItems": 64,
                        "items": {
                            "type": "array",
                            "items": { "type": "number" },
                            "minItems": 3,
                            "maxItems": 3
                        },
                        "description": "Ordered 1..=64 3D stroke points [[x, y, z], ...]."
                    },
                    "radius": {
                        "type": "number",
                        "exclusiveMinimum": 0.0,
                        "description": "Positive brush influence radius in model units."
                    },
                    "strength": {
                        "type": "number",
                        "minimum": 0.0,
                        "maximum": 2.0,
                        "default": 0.35,
                        "description": "Brush displacement strength in 0..=2.0 (default 0.35)."
                    },
                    "delta": {
                        "type": "array",
                        "items": { "type": "number" },
                        "minItems": 3,
                        "maxItems": 3,
                        "description": "3D drag displacement vector [dx, dy, dz] (required when brush='grab')."
                    },
                    "falloff": {
                        "type": "string",
                        "enum": ["smooth", "linear", "sharp", "constant"],
                        "default": "smooth",
                        "description": "Radial brush falloff profile."
                    },
                    "symmetry": {
                        "type": "string",
                        "enum": ["x", "y", "z"],
                        "description": "Optional mirror symmetry axis across the origin plane."
                    },
                    "target": {
                        "type": "string",
                        "default": "all",
                        "description": "Face target: 'all' (default), a '$role' output, or named face selection. Mutually exclusive with 'faces'."
                    },
                    "faces": {
                        "type": "array",
                        "items": { "type": "integer", "minimum": 1 },
                        "minItems": 1,
                        "description": "Explicit face IDs to sculpt. Mutually exclusive with 'target'."
                    },
                    "prepare_only": { "type": "boolean", "default": false },
                    "expected_revision": { "type": "integer", "minimum": 0 },
                    "request_id": { "type": "string" },
                    "detail": { "type": "string", "enum": ["compact", "full"], "default": "compact" }
                },
                "required": ["brush", "stroke", "radius"],
                "additionalProperties": false
            }),
            false,
        ),
        tool_def(
            "sculpt_noise",
            "Apply procedural 3D surface sculpting noise (fbm, ridged, voronoi, or rock_facet) along vertex normals with optional symmetry and spherical mask, automatically triangulating affected n-gons or holed faces in one atomic transaction.",
            json!({
                "type": "object",
                "properties": {
                    "kind": {
                        "type": "string",
                        "enum": ["fbm", "ridged", "voronoi", "rock_facet"],
                        "default": "fbm",
                        "description": "Procedural 3D noise family."
                    },
                    "amplitude": {
                        "type": "number",
                        "default": 0.12,
                        "description": "Signed displacement amplitude along vertex normals (default 0.12)."
                    },
                    "frequency": {
                        "type": "number",
                        "exclusiveMinimum": 0.0,
                        "default": 2.0,
                        "description": "Positive base spatial frequency in cycles per model unit (default 2.0)."
                    },
                    "octaves": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": 6,
                        "default": 4,
                        "description": "Number of fractal octaves (1..=6, default 4)."
                    },
                    "lacunarity": {
                        "type": "number",
                        "minimum": 1.0,
                        "maximum": 4.0,
                        "default": 2.0,
                        "description": "Per-octave frequency multiplier (1.0..=4.0, default 2.0)."
                    },
                    "gain": {
                        "type": "number",
                        "minimum": 0.1,
                        "maximum": 0.95,
                        "default": 0.5,
                        "description": "Per-octave amplitude decay (0.1..=0.95, default 0.5)."
                    },
                    "seed": {
                        "type": "integer",
                        "minimum": 0,
                        "default": 42,
                        "description": "Deterministic hash seed (default 42)."
                    },
                    "symmetry": {
                        "type": "string",
                        "enum": ["x", "y", "z"],
                        "description": "Optional mirror symmetry axis across the origin plane."
                    },
                    "center": {
                        "type": "array",
                        "items": { "type": "number" },
                        "minItems": 3,
                        "maxItems": 3,
                        "description": "Optional spherical mask center [x, y, z] (must be paired with 'radius')."
                    },
                    "radius": {
                        "type": "number",
                        "exclusiveMinimum": 0.0,
                        "description": "Optional positive spherical mask radius (must be paired with 'center')."
                    },
                    "target": {
                        "type": "string",
                        "default": "all",
                        "description": "Face target: 'all' (default), a '$role' output, or named face selection. Mutually exclusive with 'faces'."
                    },
                    "faces": {
                        "type": "array",
                        "items": { "type": "integer", "minimum": 1 },
                        "minItems": 1,
                        "description": "Explicit face IDs to displace. Mutually exclusive with 'target'."
                    },
                    "prepare_only": { "type": "boolean", "default": false },
                    "expected_revision": { "type": "integer", "minimum": 0 },
                    "request_id": { "type": "string" },
                    "detail": { "type": "string", "enum": ["compact", "full"], "default": "compact" }
                },
                "additionalProperties": false
            }),
            false,
        ),
        tool_def(
            "reshape_arap",
            "Smoothly reshape a mesh via As-Rigid-As-Possible deformation using declarative pin_region and handle_region (half_space, sphere, or selection), translation offset, XYZ rotation_deg around center (defaulting to handle centroid), and optional volume preservation.",
            json!({
                "type": "object",
                "properties": {
                    "pin_region": arap_region_schema("Region of fixed pin vertices."),
                    "handle_region": arap_region_schema("Region of moved handle vertices (any overlap with pin_region is automatically excluded)."),
                    "offset": {
                        "type": "array",
                        "items": { "type": "number" },
                        "minItems": 3,
                        "maxItems": 3,
                        "default": [0.0, 0.0, 0.0],
                        "description": "3D handle translation offset [dx, dy, dz]."
                    },
                    "rotation_deg": {
                        "type": "array",
                        "items": { "type": "number" },
                        "minItems": 3,
                        "maxItems": 3,
                        "default": [0.0, 0.0, 0.0],
                        "description": "Handle XYZ Euler rotation in degrees [rx, ry, rz] around center."
                    },
                    "center": {
                        "type": "array",
                        "items": { "type": "number" },
                        "minItems": 3,
                        "maxItems": 3,
                        "description": "Optional rotation pivot [x, y, z]; defaults to the centroid of resolved handle vertices."
                    },
                    "preserve_volume": {
                        "type": "boolean",
                        "default": false,
                        "description": "Preserve enclosed mesh volume via VolumeArap (default false)."
                    },
                    "iterations": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": 256,
                        "default": 64,
                        "description": "Maximum ARAP local/global solver iterations (1..=256, default 64)."
                    },
                    "tolerance": {
                        "type": "number",
                        "minimum": 1e-7,
                        "maximum": 1e-2,
                        "default": 1e-4,
                        "description": "Relative convergence tolerance in 1e-7..=1e-2 (default 1e-4)."
                    },
                    "prepare_only": { "type": "boolean", "default": false },
                    "expected_revision": { "type": "integer", "minimum": 0 },
                    "request_id": { "type": "string" },
                    "detail": { "type": "string", "enum": ["compact", "full"], "default": "compact" }
                },
                "required": ["pin_region", "handle_region"],
                "additionalProperties": false
            }),
            false,
        ),
    ]
}

pub(super) fn compile_sculpt_verb(
    content: &Content,
    verb: &str,
    args: &Map<String, Value>,
) -> Result<CompiledVerb> {
    match verb {
        "sculpt_stroke" => compile_sculpt_stroke(content, args),
        "sculpt_noise" => compile_sculpt_noise(content, args),
        "reshape_arap" => compile_reshape_arap(content, args),
        other => Err(format!("unknown sculpt modeling verb {other:?}").into()),
    }
}

fn parse_symmetry(
    args: &Map<String, Value>,
    tool: &str,
) -> Result<(Option<SculptSymmetry>, Option<&'static str>)> {
    match optional_str(args, "symmetry")? {
        None => Ok((None, None)),
        Some("x" | "X") => Ok((Some(SculptSymmetry::X), Some("x"))),
        Some("y" | "Y") => Ok((Some(SculptSymmetry::Y), Some("y"))),
        Some("z" | "Z") => Ok((Some(SculptSymmetry::Z), Some("z"))),
        Some(other) => Err(format!(
            "invalid {tool} symmetry {other:?}; expected \"x\", \"y\", or \"z\""
        )
        .into()),
    }
}

fn resolve_sculpt_faces(
    content: &Content,
    args: &Map<String, Value>,
    tool: &str,
) -> Result<(Vec<FaceId>, bool)> {
    let target_opt = optional_str(args, "target")?;
    let faces_opt = parse_face_ids_arg(args)?;
    if target_opt.is_some() && faces_opt.is_some() {
        return Err(format!("{tool} accepts either 'target' or 'faces', not both").into());
    }
    if let Some(faces) = faces_opt {
        let unique: BTreeSet<FaceId> = faces.iter().copied().collect();
        if unique.len() != faces.len() {
            return Err(format!("{tool} 'faces' must not contain duplicate face IDs").into());
        }
        for fid in &faces {
            if !content.mesh.faces.contains_key(fid) {
                return Err(format!("{tool} face {} not found in active mesh", fid.0).into());
            }
        }
        let targeting_all =
            !content.mesh.faces.is_empty() && unique.len() == content.mesh.faces.len();
        return Ok((faces, targeting_all));
    }

    match target_opt {
        None | Some("all") | Some("$all") => {
            if content.mesh.faces.is_empty() {
                return Err(format!(
                    "{tool} requires a non-empty mesh; build geometry first with build_primitive or sketch_extrude"
                )
                .into());
            }
            Ok((content.mesh.faces.keys().copied().collect(), true))
        }
        Some(name) => {
            let faces = match resolve_target_faces(content, Some(name)) {
                Ok(f) => f,
                Err(_) => resolve_named_entities(content, name)?
                    .into_iter()
                    .filter_map(|e| match e {
                        EntityRef::Face(id) => Some(id),
                        _ => None,
                    })
                    .collect(),
            };
            if faces.is_empty() {
                return Err(format!(
                    "{tool} target {name:?} resolved zero faces; create a face selection with select_geometry or use 'all'"
                )
                .into());
            }
            let unique: BTreeSet<FaceId> = faces.iter().copied().collect();
            let targeting_all = unique.len() == content.mesh.faces.len();
            Ok((faces, targeting_all))
        }
    }
}

fn emit_sculpt_edit_commands(
    content: &Content,
    faces: Vec<FaceId>,
    targeting_all: bool,
    edit: GameEdit,
) -> Vec<DocumentCommand> {
    let mut ngon_faces = Vec::new();
    let mut kept_faces = Vec::new();
    for &fid in &faces {
        if let Some(face) = content.mesh.faces.get(&fid)
            && (face.vertices.len() > 4 || !face.hole_starts.is_empty())
        {
            ngon_faces.push(fid);
        } else {
            kept_faces.push(fid);
        }
    }

    if ngon_faces.is_empty() {
        return vec![DocumentCommand::Operation {
            operation: Operation::Game(GameOperation::Edit { faces, edit }),
            output_prefix: None,
        }];
    }

    let mut commands = Vec::new();
    if targeting_all {
        for chunk in ngon_faces.chunks(MAX_TRIANGULATE_FACES_BATCH) {
            commands.push(DocumentCommand::Operation {
                operation: Operation::TriangulateFaces {
                    faces: chunk.to_vec(),
                },
                output_prefix: None,
            });
        }
        commands.push(DocumentCommand::ApplyToTarget {
            target: Target {
                source: Source::Query {
                    query: Query::FaceBounds {
                        min: [-1e30, -1e30, -1e30],
                        max: [1e30, 1e30, 1e30],
                        mode: BoundsMode::Intersects,
                    },
                },
                entity_kind: EntityKind::Face,
                min_count: 1,
                max_count: 100_000,
            },
            operation: SelectionOperation::Game { edit },
            output_prefix: None,
        });
        return commands;
    }

    let mut sub_targets = Vec::new();
    if !kept_faces.is_empty() {
        commands.push(DocumentCommand::SetSelection {
            name: "_sculpt_keep".into(),
            selection: Selection::faces(kept_faces),
        });
        sub_targets.push(Target {
            source: Source::Named {
                name: "$_sculpt_keep".into(),
            },
            entity_kind: EntityKind::Face,
            min_count: 1,
            max_count: 100_000,
        });
    }
    for (idx, chunk) in ngon_faces.chunks(MAX_TRIANGULATE_FACES_BATCH).enumerate() {
        let prefix = format!("_sculpt_tri_{idx}");
        commands.push(DocumentCommand::Operation {
            operation: Operation::TriangulateFaces {
                faces: chunk.to_vec(),
            },
            output_prefix: Some(prefix.clone()),
        });
        sub_targets.push(Target {
            source: Source::Named {
                name: format!("${prefix}.faces"),
            },
            entity_kind: EntityKind::Face,
            min_count: 1,
            max_count: 100_000,
        });
    }
    let target = if sub_targets.len() == 1 {
        sub_targets.into_iter().next().unwrap()
    } else {
        Target {
            source: Source::Union {
                targets: sub_targets,
            },
            entity_kind: EntityKind::Face,
            min_count: 1,
            max_count: 100_000,
        }
    };
    commands.push(DocumentCommand::ApplyToTarget {
        target,
        operation: SelectionOperation::Game { edit },
        output_prefix: None,
    });
    commands
}

fn compile_sculpt_stroke(content: &Content, args: &Map<String, Value>) -> Result<CompiledVerb> {
    let brush_str = require_str(args, "brush")?;
    let brush = match brush_str {
        "inflate" => SculptBrushKind::Inflate,
        "deflate" => SculptBrushKind::Deflate,
        "grab" => SculptBrushKind::Grab,
        "crease" => SculptBrushKind::Crease,
        "pinch" => SculptBrushKind::Pinch,
        "flatten" => SculptBrushKind::Flatten,
        "smooth" => SculptBrushKind::Smooth,
        other => {
            return Err(format!(
                "invalid sculpt_stroke brush {other:?}; expected inflate, deflate, grab, crease, pinch, flatten, or smooth"
            )
            .into());
        }
    };

    let stroke_val = args
        .get("stroke")
        .filter(|v| !v.is_null())
        .ok_or("sculpt_stroke requires a 'stroke' array of 1..=64 [x, y, z] points")?;
    let raw_stroke: Vec<[f64; 3]> = serde_json::from_value(stroke_val.clone())
        .map_err(|e| format!("sculpt_stroke 'stroke' must be an array of [x, y, z] points: {e}"))?;
    if raw_stroke.is_empty() || raw_stroke.len() > MAX_STROKE_POINTS {
        return Err(format!(
            "sculpt_stroke 'stroke' requires 1..={MAX_STROKE_POINTS} points (got {})",
            raw_stroke.len()
        )
        .into());
    }
    let mut stroke = Vec::with_capacity(raw_stroke.len());
    for (idx, p) in raw_stroke.into_iter().enumerate() {
        if p.iter().any(|x| !x.is_finite()) {
            return Err(
                format!("sculpt_stroke stroke[{idx}] must contain finite coordinates").into(),
            );
        }
        stroke.push(to_f32_vec3(p, "sculpt_stroke point")?);
    }

    let radius_f64 = require_f64(args, "radius")?;
    if radius_f64 <= 0.0 {
        return Err("sculpt_stroke 'radius' must be positive".into());
    }
    let radius = radius_f64 as f32;
    if !radius.is_finite() || radius <= 0.0 {
        return Err("sculpt_stroke 'radius' exceeds finite positive f32".into());
    }

    let strength_f64 = optional_f64(args, "strength")?.unwrap_or(0.35);
    if !(0.0..=2.0).contains(&strength_f64) {
        return Err(
            format!("sculpt_stroke 'strength' must be in 0.0..=2.0 (got {strength_f64})").into(),
        );
    }
    let strength = strength_f64 as f32;

    let delta = match optional_vec3_f64(args, "delta")? {
        Some(v) => Some(to_f32_vec3(v, "sculpt_stroke delta")?),
        None => None,
    };
    if brush == SculptBrushKind::Grab && delta.is_none() {
        return Err("sculpt_stroke(brush='grab') requires 'delta' [dx, dy, dz]".into());
    }

    let falloff = match optional_str(args, "falloff")?.unwrap_or("smooth") {
        "smooth" => SculptFalloff::Smooth,
        "linear" => SculptFalloff::Linear,
        "sharp" => SculptFalloff::Sharp,
        "constant" => SculptFalloff::Constant,
        other => {
            return Err(format!(
                "invalid sculpt_stroke falloff {other:?}; expected smooth, linear, sharp, or constant"
            )
            .into());
        }
    };

    let (symmetry, symmetry_str) = parse_symmetry(args, "sculpt_stroke")?;
    let (faces, targeting_all) = resolve_sculpt_faces(content, args, "sculpt_stroke")?;
    let affected_faces = faces.len();
    let stroke_points = stroke.len();

    let edit = GameEdit::SculptStroke {
        brush,
        stroke,
        radius,
        strength,
        delta,
        falloff,
        symmetry,
    };
    let commands = emit_sculpt_edit_commands(content, faces, targeting_all, edit);

    let mut extra = Map::new();
    extra.insert("brush".into(), json!(brush_str));
    extra.insert("stroke_points".into(), json!(stroke_points));
    extra.insert("radius".into(), json!(radius));
    extra.insert("strength".into(), json!(strength));
    extra.insert("symmetry".into(), json!(symmetry_str));
    extra.insert("affected_faces".into(), json!(affected_faces));
    Ok(CompiledVerb {
        commands,
        extra_metadata: extra,
    })
}

fn compile_sculpt_noise(content: &Content, args: &Map<String, Value>) -> Result<CompiledVerb> {
    let kind_str = optional_str(args, "kind")?.unwrap_or("fbm");
    let kind = match kind_str {
        "fbm" => SculptNoiseKind::Fbm,
        "ridged" => SculptNoiseKind::Ridged,
        "voronoi" => SculptNoiseKind::Voronoi,
        "rock_facet" => SculptNoiseKind::RockFacet,
        other => {
            return Err(format!(
                "invalid sculpt_noise kind {other:?}; expected fbm, ridged, voronoi, or rock_facet"
            )
            .into());
        }
    };

    let amplitude_f64 = optional_f64(args, "amplitude")?.unwrap_or(0.12);
    let amplitude = amplitude_f64 as f32;
    if !amplitude.is_finite() {
        return Err("sculpt_noise 'amplitude' exceeds finite f32 range".into());
    }

    let frequency_f64 = optional_f64(args, "frequency")?.unwrap_or(2.0);
    if frequency_f64 <= 0.0 {
        return Err("sculpt_noise 'frequency' must be positive".into());
    }
    let frequency = frequency_f64 as f32;
    if !frequency.is_finite() || frequency <= 0.0 {
        return Err("sculpt_noise 'frequency' exceeds finite positive f32".into());
    }

    let octaves = optional_u32(args, "octaves")?.unwrap_or(4);
    if !(1..=6).contains(&octaves) {
        return Err(format!("sculpt_noise 'octaves' must be in 1..=6 (got {octaves})").into());
    }

    let lacunarity_f64 = optional_f64(args, "lacunarity")?.unwrap_or(2.0);
    if !(1.0..=4.0).contains(&lacunarity_f64) {
        return Err(format!(
            "sculpt_noise 'lacunarity' must be in 1.0..=4.0 (got {lacunarity_f64})"
        )
        .into());
    }
    let lacunarity = lacunarity_f64 as f32;

    let gain_f64 = optional_f64(args, "gain")?.unwrap_or(0.5);
    if !(0.1..=0.95).contains(&gain_f64) {
        return Err(format!("sculpt_noise 'gain' must be in 0.1..=0.95 (got {gain_f64})").into());
    }
    let gain = gain_f64 as f32;

    let seed = optional_u32(args, "seed")?.unwrap_or(42);
    let (symmetry, symmetry_str) = parse_symmetry(args, "sculpt_noise")?;

    let center_opt = optional_vec3_f64(args, "center")?;
    let radius_opt = optional_f64(args, "radius")?;
    if center_opt.is_some() != radius_opt.is_some() {
        return Err(
            "sculpt_noise requires 'center' and 'radius' to be provided together (or both omitted)"
                .into(),
        );
    }
    let center = match center_opt {
        Some(c) => Some(to_f32_vec3(c, "sculpt_noise center")?),
        None => None,
    };
    let radius = match radius_opt {
        Some(r) => {
            if r <= 0.0 {
                return Err("sculpt_noise 'radius' must be positive".into());
            }
            let rf = r as f32;
            if !rf.is_finite() || rf <= 0.0 {
                return Err("sculpt_noise 'radius' exceeds finite positive f32".into());
            }
            Some(rf)
        }
        None => None,
    };

    let (faces, targeting_all) = resolve_sculpt_faces(content, args, "sculpt_noise")?;
    let affected_faces = faces.len();

    let edit = GameEdit::SculptNoise {
        noise_kind: kind,
        amplitude,
        frequency,
        octaves,
        lacunarity,
        gain,
        seed,
        symmetry,
        center,
        radius,
    };
    let commands = emit_sculpt_edit_commands(content, faces, targeting_all, edit);

    let mut extra = Map::new();
    extra.insert("kind".into(), json!(kind_str));
    extra.insert("amplitude".into(), json!(amplitude));
    extra.insert("frequency".into(), json!(frequency));
    extra.insert("octaves".into(), json!(octaves));
    extra.insert("seed".into(), json!(seed));
    extra.insert("symmetry".into(), json!(symmetry_str));
    extra.insert("affected_faces".into(), json!(affected_faces));
    Ok(CompiledVerb {
        commands,
        extra_metadata: extra,
    })
}

fn resolve_arap_region(
    content: &Content,
    args: &Map<String, Value>,
    field_name: &str,
) -> Result<Vec<VertexId>> {
    let region_obj = args
        .get(field_name)
        .and_then(Value::as_object)
        .ok_or_else(|| format!("reshape_arap requires an object {field_name:?}"))?;
    let kind = require_str(region_obj, "kind")?;
    match kind {
        "half_space" => {
            let origin = optional_vec3_f64(region_obj, "origin")?.ok_or_else(|| {
                format!("reshape_arap {field_name}(kind='half_space') requires 'origin' [x, y, z]")
            })?;
            let normal_raw = optional_vec3_f64(region_obj, "normal")?.ok_or_else(|| {
                format!("reshape_arap {field_name}(kind='half_space') requires 'normal' [x, y, z]")
            })?;
            let normal = normalize_f64(normal_raw, &format!("{field_name}.normal"))?;
            let mut matched = Vec::new();
            for (&vid, &pos) in &content.mesh.vertices {
                let d = (f64::from(pos[0]) - origin[0]) * normal[0]
                    + (f64::from(pos[1]) - origin[1]) * normal[1]
                    + (f64::from(pos[2]) - origin[2]) * normal[2];
                if d >= 0.0 {
                    matched.push(vid);
                }
            }
            Ok(matched)
        }
        "sphere" => {
            let center = optional_vec3_f64(region_obj, "center")?.ok_or_else(|| {
                format!("reshape_arap {field_name}(kind='sphere') requires 'center' [x, y, z]")
            })?;
            let radius = require_f64(region_obj, "radius")?;
            if radius <= 0.0 {
                return Err(format!(
                    "reshape_arap {field_name}(kind='sphere') 'radius' must be positive"
                )
                .into());
            }
            let r2 = radius * radius;
            let mut matched = Vec::new();
            for (&vid, &pos) in &content.mesh.vertices {
                let dx = f64::from(pos[0]) - center[0];
                let dy = f64::from(pos[1]) - center[1];
                let dz = f64::from(pos[2]) - center[2];
                if dx * dx + dy * dy + dz * dz <= r2 {
                    matched.push(vid);
                }
            }
            Ok(matched)
        }
        "selection" => {
            let target = require_str(region_obj, "target")?;
            resolve_target_vertices(content, Some(target))
        }
        other => Err(format!(
            "invalid reshape_arap {field_name} kind {other:?}; expected \"half_space\", \"sphere\", or \"selection\""
        )
        .into()),
    }
}

fn vertex_connected_components(mesh: &PolyMesh) -> Vec<Vec<VertexId>> {
    let mut adj: BTreeMap<VertexId, Vec<VertexId>> = BTreeMap::new();
    for &vid in mesh.vertices.keys() {
        adj.entry(vid).or_default();
    }
    for face in mesh.faces.values() {
        if face.vertices.len() >= 2 {
            for w in face.vertices.windows(2) {
                adj.entry(w[0]).or_default().push(w[1]);
                adj.entry(w[1]).or_default().push(w[0]);
            }
            if let (Some(&first), Some(&last)) = (face.vertices.first(), face.vertices.last()) {
                adj.entry(first).or_default().push(last);
                adj.entry(last).or_default().push(first);
            }
        }
    }
    let mut visited = BTreeSet::new();
    let mut comps = Vec::new();
    for &seed in mesh.vertices.keys() {
        if !visited.insert(seed) {
            continue;
        }
        let mut stack = vec![seed];
        let mut comp = Vec::new();
        while let Some(v) = stack.pop() {
            comp.push(v);
            if let Some(nbrs) = adj.get(&v) {
                for &n in nbrs {
                    if visited.insert(n) {
                        stack.push(n);
                    }
                }
            }
        }
        comp.sort();
        comps.push(comp);
    }
    comps
}

fn compile_reshape_arap(content: &Content, args: &Map<String, Value>) -> Result<CompiledVerb> {
    if content.mesh.vertices.is_empty() || content.mesh.faces.is_empty() {
        return Err(
            "reshape_arap requires a non-empty mesh; build geometry first with build_primitive or sketch_extrude"
                .into(),
        );
    }

    let pins = resolve_arap_region(content, args, "pin_region")?;
    if pins.is_empty() {
        return Err(
            "reshape_arap 'pin_region' matched zero vertices; adjust origin/normal, center/radius, or selection"
                .into(),
        );
    }
    let pin_set: BTreeSet<VertexId> = pins.iter().copied().collect();

    let raw_handles = resolve_arap_region(content, args, "handle_region")?;
    let handle_verts: Vec<VertexId> = raw_handles
        .into_iter()
        .filter(|v| !pin_set.contains(v))
        .collect();
    if handle_verts.is_empty() {
        return Err(
            "reshape_arap 'handle_region' matched zero non-pinned vertices (after excluding overlap with pin_region); adjust handle_region or pin_region"
                .into(),
        );
    }

    let offset_f64 = optional_vec3_f64(args, "offset")?.unwrap_or([0.0, 0.0, 0.0]);
    let offset = to_f32_vec3(offset_f64, "reshape_arap offset")?;

    let rotation_deg = optional_vec3_f64(args, "rotation_deg")?.unwrap_or([0.0, 0.0, 0.0]);
    let matrix = to_f32_mat3(euler_xyz_matrix_f64(rotation_deg))?;

    let center_f64 = match optional_vec3_f64(args, "center")? {
        Some(c) => c,
        None => {
            let mut sum = [0.0f64; 3];
            for vid in &handle_verts {
                let p = content.mesh.vertices[vid];
                sum[0] += f64::from(p[0]);
                sum[1] += f64::from(p[1]);
                sum[2] += f64::from(p[2]);
            }
            let inv = 1.0 / (handle_verts.len() as f64);
            [sum[0] * inv, sum[1] * inv, sum[2] * inv]
        }
    };
    let center = to_f32_vec3(center_f64, "reshape_arap center")?;

    let preserve_volume = optional_bool(args, "preserve_volume", false)?;
    let iterations = optional_u32(args, "iterations")?.unwrap_or(64);
    if !(1..=256).contains(&iterations) {
        return Err(
            format!("reshape_arap 'iterations' must be in 1..=256 (got {iterations})").into(),
        );
    }
    let tolerance_f64 = optional_f64(args, "tolerance")?.unwrap_or(1e-4);
    if !(1e-7..=1e-2).contains(&tolerance_f64) {
        return Err(format!(
            "reshape_arap 'tolerance' must be in 1e-7..=1e-2 (got {tolerance_f64})"
        )
        .into());
    }
    let tolerance = tolerance_f64 as f32;

    // ArapDeform requires triangles or explicit-diagonal quads without holes.
    let faces_to_triangulate: Vec<FaceId> = content
        .mesh
        .faces
        .iter()
        .filter_map(|(&fid, face)| {
            (!face.hole_starts.is_empty()
                || (face.vertices.len() > 3 && face.quad_diagonal.is_none()))
            .then_some(fid)
        })
        .collect();

    let mut commands = Vec::with_capacity(
        faces_to_triangulate
            .len()
            .div_ceil(MAX_TRIANGULATE_FACES_BATCH)
            + 1,
    );
    for chunk in faces_to_triangulate.chunks(MAX_TRIANGULATE_FACES_BATCH) {
        commands.push(DocumentCommand::Operation {
            operation: Operation::TriangulateFaces {
                faces: chunk.to_vec(),
            },
            output_prefix: None,
        });
    }

    let all_verts: Vec<VertexId> = content.mesh.vertices.keys().copied().collect();
    let pin_vertices = pins.len();
    let handle_vertices = handle_verts.len();
    let handle = arap_deform::Handle {
        vertices: handle_verts,
        center,
        matrix,
        offset,
    };

    let operation = if preserve_volume {
        let components = vertex_connected_components(&content.mesh);
        Operation::VolumeArap {
            vertices: all_verts,
            pins,
            handles: vec![handle],
            params: arap_deform::VolumeParams {
                iterations,
                tolerance,
                volume_tolerance: 1e-3,
                components,
            },
        }
    } else {
        Operation::ArapDeform {
            vertices: all_verts,
            pins,
            handles: vec![handle],
            params: arap_deform::Params {
                iterations,
                tolerance,
            },
        }
    };

    commands.push(DocumentCommand::Operation {
        operation,
        output_prefix: None,
    });

    let mut extra = Map::new();
    extra.insert("pin_vertices".into(), json!(pin_vertices));
    extra.insert("handle_vertices".into(), json!(handle_vertices));
    extra.insert("preserve_volume".into(), json!(preserve_volume));
    extra.insert("offset".into(), json!(offset));
    extra.insert("rotation_deg".into(), json!(rotation_deg));
    if !faces_to_triangulate.is_empty() {
        extra.insert(
            "auto_triangulated_faces".into(),
            json!(faces_to_triangulate.len()),
        );
    }
    Ok(CompiledVerb {
        commands,
        extra_metadata: extra,
    })
}
