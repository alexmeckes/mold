//! Bounded OBJ ingestion with explicit coordinate, attribute and repair policy.
use crate::{FaceId, PolyMesh, VertexId};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
const MAX_TEXT: usize = 16 * 1024 * 1024;
const MAX_LINE: usize = 1024 * 1024;
pub const MAX_ITEMS: usize = 100_000;
pub const MAX_RECORDS: usize = 200_000;
pub const MAX_METADATA_DIAGNOSTICS: usize = 1024;
pub const MAX_MATERIALS: usize = 4096;
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum RepairPolicy {
    #[default]
    Reject,
    WeldExact,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct ImportOptions {
    pub units_scale: f64,
    pub coordinate_bound: f64,
    pub max_rounding_error: f64,
    pub triangulate: bool,
    pub repair: RepairPolicy,
}
impl Default for ImportOptions {
    fn default() -> Self {
        Self {
            units_scale: 1.,
            coordinate_bound: 1e6,
            max_rounding_error: 1e-5,
            triangulate: false,
            repair: RepairPolicy::Reject,
        }
    }
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SourceEntity {
    pub kind: String,
    pub index: usize,
    pub persistent_id: Option<u64>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ImportDiagnostic {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub destination: Option<SourceEntity>,
    pub line: Option<usize>,
    pub condition: String,
    pub message: String,
    pub entity: Option<SourceEntity>,
}
#[derive(
    Debug, Clone, PartialEq, Eq, Serialize, Deserialize, thiserror::Error, schemars::JsonSchema,
)]
#[error("OBJ {condition} at line {line:?}: {message}")]
#[serde(deny_unknown_fields)]
pub struct ImportError {
    pub line: Option<usize>,
    pub condition: String,
    pub message: String,
    pub entity: Option<SourceEntity>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ImportResult {
    pub mesh: PolyMesh,
    pub materials: BTreeMap<u32, String>,
    pub diagnostics: Vec<ImportDiagnostic>,
    pub suppressed_metadata_diagnostics: usize,
    pub face_lines: BTreeMap<FaceId, usize>,
    pub vertex_lines: BTreeMap<VertexId, usize>,
    pub welded_vertices: BTreeMap<VertexId, VertexId>,
    pub source_vertex_count: usize,
    pub source_face_count: usize,
    pub options: ImportOptions,
}
fn error(line: Option<usize>, condition: &str, message: impl Into<String>) -> ImportError {
    ImportError {
        line,
        condition: condition.into(),
        message: message.into(),
        entity: None,
    }
}
fn validation_error(e: crate::ModelError, lines: &BTreeMap<FaceId, usize>) -> ImportError {
    let face = if let crate::ModelError::Intersection { diagnostics, .. } = &e {
        diagnostics.first().map(|d| d.faces[0])
    } else {
        None
    };
    let mut error = error(
        face.and_then(|f| lines.get(&f).copied()),
        if face.is_some() {
            "spatial_intersection"
        } else {
            "validation_failed"
        },
        e.to_string(),
    );
    if let Some(face) = face {
        error.entity = Some(SourceEntity {
            kind: "face".into(),
            index: lines.keys().position(|f| *f == face).map_or(0, |i| i + 1),
            persistent_id: Some(face.0),
        });
    }
    error
}
fn warning(line: usize, condition: &str, message: impl Into<String>) -> ImportDiagnostic {
    ImportDiagnostic {
        destination: None,
        line: Some(line),
        condition: condition.into(),
        message: message.into(),
        entity: None,
    }
}
#[derive(Default)]
struct DiagnosticLog {
    items: Vec<ImportDiagnostic>,
    metadata_count: usize,
    suppressed: usize,
}
impl DiagnosticLog {
    fn push(&mut self, item: ImportDiagnostic) {
        if item.condition == "exact_vertex_weld" {
            self.items.push(item);
        } else if self.metadata_count < MAX_METADATA_DIAGNOSTICS {
            self.metadata_count += 1;
            self.items.push(item);
        } else {
            self.suppressed += 1;
        }
    }
    fn finish(mut self) -> (Vec<ImportDiagnostic>, usize) {
        if self.suppressed > 0 {
            self.items.push(ImportDiagnostic {
                line: None,
                condition: "metadata_diagnostics_truncated".into(),
                message: format!(
                    "{} further metadata/default-attribute warnings suppressed after limit {}",
                    self.suppressed, MAX_METADATA_DIAGNOSTICS
                ),
                entity: None,
                destination: None,
            });
        }
        (self.items, self.suppressed)
    }
}
fn number(token: &str, line: usize) -> Result<f64, ImportError> {
    let value = token.parse::<f64>().map_err(|_| {
        error(
            Some(line),
            "invalid_number",
            format!("invalid number {token:?}"),
        )
    })?;
    if !value.is_finite() {
        return Err(error(
            Some(line),
            "nonfinite_number",
            "NaN/infinity are not accepted",
        ));
    }
    Ok(value)
}
fn convert(value: f64, options: &ImportOptions, line: usize) -> Result<f32, ImportError> {
    mesh_core::checked_f32(value, options.coordinate_bound, options.max_rounding_error)
        .map_err(|e| error(Some(line), "coordinate_conversion", e.to_string()))
}
fn index(token: &str, count: usize, line: usize, domain: &str) -> Result<usize, ImportError> {
    let i = token.parse::<i64>().map_err(|_| {
        error(
            Some(line),
            "invalid_index",
            format!("invalid {domain} index {token:?}"),
        )
    })?;
    let resolved = if i > 0 {
        i - 1
    } else if i < 0 {
        count as i64 + i
    } else {
        -1
    };
    if resolved < 0 || resolved as usize >= count {
        return Err(error(
            Some(line),
            "index_out_of_bounds",
            format!("{domain} index {i} outside {count} preceding records"),
        ));
    }
    Ok(resolved as usize)
}
fn arity(tokens: &[&str], needed: usize, line: usize, record: &str) -> Result<(), ImportError> {
    if tokens.len() != needed {
        return Err(error(
            Some(line),
            "unsupported_record_arity",
            format!(
                "{record} needs {needed} values; optional colors/homogeneous/extra channels are unsupported"
            ),
        ));
    }
    Ok(())
}
/// All references resolve against preceding records. Negative OBJ indices are
/// relative to their own position/UV/normal domain. No external file is fetched.
pub fn import_obj(
    text: &str,
    options: &ImportOptions,
    start_id: u64,
) -> Result<ImportResult, ImportError> {
    if text.len() > MAX_TEXT {
        return Err(error(None, "input_budget", "OBJ text exceeds 16 MiB"));
    }
    if start_id == 0 {
        return Err(error(None, "invalid_allocator", "start_id must be nonzero"));
    }
    if !options.units_scale.is_finite()
        || options.units_scale <= 0.
        || !options.coordinate_bound.is_finite()
        || options.coordinate_bound <= 0.
        || !options.max_rounding_error.is_finite()
        || options.max_rounding_error < 0.
    {
        return Err(error(
            None,
            "invalid_options",
            "positive finite units_scale/coordinate_bound and nonnegative finite rounding error required",
        ));
    }
    let mut mesh = PolyMesh {
        next_id: start_id,
        ..Default::default()
    };
    let mut positions = vec![];
    let mut texcoords = Vec::<[f32; 2]>::new();
    let mut normal_count = 0usize;
    let mut materials = BTreeMap::from([(0, "default".into())]);
    let mut names = BTreeMap::from([("default".to_owned(), 0u32)]);
    let mut material = 0;
    let mut next_material_id = 1u32;
    let mut diagnostics = DiagnosticLog::default();
    let mut record_count = 0usize;
    let mut face_lines = BTreeMap::new();
    let mut vertex_lines = BTreeMap::new();
    let mut source_face_count = 0;
    for (line_index, raw) in text.lines().enumerate() {
        let line = line_index + 1;
        if raw.len() > MAX_LINE {
            return Err(error(Some(line), "line_budget", "OBJ line exceeds 1 MiB"));
        }
        let content = raw.split('#').next().unwrap_or("").trim();
        if content.is_empty() {
            continue;
        }
        if content.ends_with('\\') {
            return Err(error(
                Some(line),
                "unsupported_continuation",
                "line continuations are not supported",
            ));
        }
        record_count += 1;
        if record_count > MAX_RECORDS {
            return Err(error(
                Some(line),
                "record_budget",
                format!("OBJ exceeds {MAX_RECORDS} nonempty records"),
            ));
        }
        let mut parts = content.split_whitespace();
        let record = parts.next().unwrap();
        let args = parts.collect::<Vec<_>>();
        match record {
            "v" => {
                arity(&args, 3, line, "v")?;
                if positions.len() >= MAX_ITEMS {
                    return Err(error(
                        Some(line),
                        "entity_budget",
                        "more than 100000 positions",
                    ));
                }
                let mut p = [0.; 3];
                for k in 0..3 {
                    p[k] = convert(number(args[k], line)? * options.units_scale, options, line)?;
                }
                let id = crate::add_vertex(&mut mesh, p)
                    .map_err(|e| error(Some(line), "allocator_exhausted", e.to_string()))?;
                positions.push(id);
                vertex_lines.insert(id, line);
            }
            "vt" => {
                if args.is_empty() || args.len() > 2 {
                    return Err(error(
                        Some(line),
                        "unsupported_uv_arity",
                        "texture coordinates support one or two components",
                    ));
                }
                if texcoords.len() >= MAX_ITEMS {
                    return Err(error(
                        Some(line),
                        "entity_budget",
                        "more than 100000 texture coordinates",
                    ));
                }
                let u = convert(number(args[0], line)?, options, line)?;
                let v = if args.len() == 2 {
                    convert(number(args[1], line)?, options, line)?
                } else {
                    0.
                };
                texcoords.push([u, v]);
            }
            "vn" => {
                arity(&args, 3, line, "vn")?;
                let n = [
                    number(args[0], line)?,
                    number(args[1], line)?,
                    number(args[2], line)?,
                ];
                if n.iter().all(|v| *v == 0.) {
                    return Err(error(Some(line), "invalid_normal", "zero normal vector"));
                }
                if normal_count >= MAX_ITEMS {
                    return Err(error(
                        Some(line),
                        "entity_budget",
                        "more than 100000 normals",
                    ));
                }
                normal_count += 1;
                diagnostics.push(warning(
                    line,
                    "normal_attribute_dropped",
                    "normal validated but not stored: logical model has no authored normal domain",
                ));
            }
            "f" => {
                if args.len() < 3 || args.len() > 4096 {
                    return Err(error(
                        Some(line),
                        "face_budget",
                        "polygons require 3..4096 corners",
                    ));
                }
                if source_face_count >= MAX_ITEMS {
                    return Err(error(Some(line), "entity_budget", "more than 100000 faces"));
                }
                let mut vertices = vec![];
                let mut uvs = vec![];
                let mut missing_uv = false;
                for token in args {
                    let fields = token.split('/').collect::<Vec<_>>();
                    if fields.is_empty() || fields.len() > 3 || fields[0].is_empty() {
                        return Err(error(
                            Some(line),
                            "invalid_corner",
                            "corner must be v, v/vt, v//vn or v/vt/vn",
                        ));
                    }
                    vertices.push(positions[index(fields[0], positions.len(), line, "position")?]);
                    if fields.len() > 1 && !fields[1].is_empty() {
                        uvs.push(texcoords[index(fields[1], texcoords.len(), line, "texture")?]);
                    } else {
                        missing_uv = true;
                        uvs.push([0.; 2]);
                    }
                    if fields.len() == 3 {
                        if fields[2].is_empty() {
                            return Err(error(
                                Some(line),
                                "invalid_corner",
                                "trailing empty normal index",
                            ));
                        }
                        index(fields[2], normal_count, line, "normal")?;
                    } else if fields.len() == 2 && fields[1].is_empty() {
                        return Err(error(
                            Some(line),
                            "invalid_corner",
                            "trailing empty texture index",
                        ));
                    }
                }
                let id = crate::add_face(&mut mesh, vertices, uvs, material)
                    .map_err(|e| error(Some(line), "allocator_exhausted", e.to_string()))?;
                face_lines.insert(id, line);
                source_face_count += 1;
                if missing_uv {
                    diagnostics.push(warning(
                        line,
                        "missing_uv_zero_default",
                        "absent per-corner texture coordinates explicitly defaulted to [0,0]",
                    ));
                }
            }
            "usemtl" => {
                if args.len() != 1 {
                    return Err(error(
                        Some(line),
                        "invalid_material",
                        "usemtl requires one nonempty material name",
                    ));
                }
                let name = args[0].to_owned();
                material = if let Some(&id) = names.get(&name) {
                    id
                } else {
                    if names.len() >= MAX_MATERIALS {
                        return Err(error(
                            Some(line),
                            "material_budget",
                            format!("OBJ exceeds {MAX_MATERIALS} unique material names"),
                        ));
                    }
                    let preferred = name
                        .strip_prefix("material_")
                        .and_then(|v| v.parse::<u32>().ok())
                        .filter(|id| {
                            !materials.contains_key(id)
                                || (*id == 0
                                    && materials[id] == "default"
                                    && !mesh.faces.values().any(|f| f.material == 0))
                        });
                    let id = if let Some(id) = preferred {
                        id
                    } else {
                        while materials.contains_key(&next_material_id) {
                            next_material_id =
                                next_material_id.checked_add(1).ok_or_else(|| {
                                    error(Some(line), "material_budget", "material IDs exhausted")
                                })?;
                        }
                        let id = next_material_id;
                        next_material_id = next_material_id.checked_add(1).ok_or_else(|| {
                            error(Some(line), "material_budget", "material IDs exhausted")
                        })?;
                        id
                    };
                    names.insert(name.clone(), id);
                    materials.insert(id, name);
                    id
                };
            }
            "mtllib" => {
                if args.is_empty() {
                    return Err(error(
                        Some(line),
                        "invalid_material_library",
                        "mtllib requires filename",
                    ));
                }
                diagnostics.push(warning(
                    line,
                    "external_material_library_not_loaded",
                    format!(
                        "material names preserved; no external MTL files fetched: {}",
                        args.join(" ")
                    ),
                ));
            }
            "o" | "g" => {
                diagnostics.push(warning(
                    line,
                    "group_metadata_not_stored",
                    format!(
                        "{record} metadata not represented in PolyMesh: {}",
                        args.join(" ")
                    ),
                ));
            }
            "s" => {
                if args.len() != 1 {
                    return Err(error(
                        Some(line),
                        "invalid_smoothing",
                        "s requires one smoothing group token",
                    ));
                }
                if args[0] != "off" && args[0] != "0" && args[0].parse::<u32>().is_err() {
                    return Err(error(
                        Some(line),
                        "invalid_smoothing",
                        "invalid smoothing group",
                    ));
                }
                diagnostics.push(warning(
                    line,
                    "smoothing_metadata_not_stored",
                    format!("authored smoothing group {} is not represented", args[0]),
                ));
            }
            _ => {
                return Err(error(
                    Some(line),
                    "unsupported_record",
                    format!(
                        "unsupported OBJ record {record:?}; curves, lines, points and unknown geometry are rejected"
                    ),
                ));
            }
        }
    }
    if source_face_count == 0 {
        return Err(error(
            None,
            "missing_surface",
            "OBJ must contain polygon faces",
        ));
    }
    if options.triangulate {
        let expanded = mesh
            .faces
            .values()
            .try_fold(0usize, |sum, f| sum.checked_add(f.vertices.len() - 2))
            .ok_or_else(|| {
                error(
                    None,
                    "derived_face_budget",
                    "triangulation face count overflow",
                )
            })?;
        if expanded > MAX_ITEMS {
            return Err(error(
                None,
                "derived_face_budget",
                format!("triangulation would emit {expanded} faces, exceeding {MAX_ITEMS}"),
            ));
        }
    }
    let mut welded_vertices = BTreeMap::new();
    if options.repair == RepairPolicy::WeldExact {
        let mut canonical: BTreeMap<[u32; 3], (VertexId, usize)> = BTreeMap::new();
        for (source_index, &source) in positions.iter().enumerate() {
            let key = mesh.vertices[&source].map(|v| if v == 0. { 0 } else { v.to_bits() });
            if let Some(&(destination, destination_index)) = canonical.get(&key) {
                welded_vertices.insert(source, destination);
                diagnostics.push(ImportDiagnostic{line:vertex_lines.get(&source).copied(),condition:"exact_vertex_weld".into(),message:format!("explicit exact represented-coordinate weld: source vertex {} -> canonical vertex {}; corner UVs/materials retained",source.0,destination.0),entity:Some(SourceEntity{kind:"vertex".into(),index:source_index+1,persistent_id:Some(source.0)}),destination:Some(SourceEntity{kind:"vertex".into(),index:destination_index+1,persistent_id:Some(destination.0)})});
            } else {
                canonical.insert(key, (source, source_index));
            }
        }
        for face in mesh.faces.values_mut() {
            for vertex in &mut face.vertices {
                if let Some(destination) = welded_vertices.get(vertex) {
                    *vertex = *destination;
                }
            }
        }
        for source in welded_vertices.keys() {
            mesh.vertices.remove(source);
            vertex_lines.remove(source);
        }
    }
    crate::rebuild_edges(&mut mesh)
        .map_err(|e| error(None, "topology_construction", e.to_string()))?;
    crate::validate_topology(&mesh).map_err(|e| error(None, "validation_failed", e.to_string()))?;
    if options.triangulate {
        let original = mesh.clone();
        let triangles = crate::triangulate(&original)
            .map_err(|e| error(None, "triangulation_failed", e.to_string()))?;
        mesh.faces.clear();
        let mut lines = BTreeMap::new();
        for (i, t) in triangles.mesh.triangles.iter().enumerate() {
            let source = triangles.triangle_faces[i];
            let vertices = t
                .iter()
                .map(|&v| triangles.vertex_ids[v as usize])
                .collect();
            let uv = triangles.mesh.corner_uvs[i].to_vec();
            let id = crate::add_face(&mut mesh, vertices, uv, original.faces[&source].material)
                .map_err(|e| error(None, "allocator_exhausted", e.to_string()))?;
            lines.insert(id, face_lines[&source]);
        }
        face_lines = lines;
        crate::rebuild_edges(&mut mesh)
            .map_err(|e| error(None, "topology_construction", e.to_string()))?;
    }
    // UV discontinuity is an authored seam; geometric vertices are not duplicated.
    // Index actual polygon sides once, rather than scanning every face per edge.
    let mut edge_uvs: BTreeMap<[VertexId; 2], Vec<[[u32; 2]; 2]>> = BTreeMap::new();
    for face in mesh.faces.values() {
        for k in 0..face.vertices.len() {
            let j = (k + 1) % face.vertices.len();
            let mut vertices = [face.vertices[k], face.vertices[j]];
            let mut uvs = [
                face.corner_uvs[k].map(f32::to_bits),
                face.corner_uvs[j].map(f32::to_bits),
            ];
            if vertices[0] > vertices[1] {
                vertices.swap(0, 1);
                uvs.swap(0, 1);
            }
            edge_uvs.entry(vertices).or_default().push(uvs);
        }
    }
    for edge in mesh.edges.values_mut() {
        let mut key = edge.vertices;
        key.sort();
        let values = &edge_uvs[&key];
        edge.seam = values.len() == 2 && values[0] != values[1];
    }
    crate::validate(&mesh).map_err(|e| validation_error(e, &face_lines))?;
    let (diagnostics, suppressed_metadata_diagnostics) = diagnostics.finish();
    Ok(ImportResult {
        mesh,
        materials,
        diagnostics,
        suppressed_metadata_diagnostics,
        face_lines,
        vertex_lines,
        welded_vertices,
        source_vertex_count: positions.len(),
        source_face_count,
        options: options.clone(),
    })
}

fn obj_material_token(
    slot: u32,
    materials: &BTreeMap<u32, crate::game::export::Material>,
) -> String {
    if let Some(name) = materials.get(&slot).and_then(|m| m.name.as_deref())
        && !name.is_empty()
        && !name.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return name.to_owned();
    }
    format!("material_{slot}")
}

/// Export a validated [`PolyMesh`] into a deterministic Wavefront `.obj` string preserving
/// polygon faces, corner UVs, split corner normals, and `usemtl` material tokens.
pub fn mesh_to_obj_string(
    mesh: &PolyMesh,
    materials: &BTreeMap<u32, crate::game::export::Material>,
) -> Result<String, crate::ModelError> {
    use std::fmt::Write;

    if mesh.faces.is_empty() || mesh.vertices.is_empty() {
        return Err(crate::invalid("cannot export an empty mesh to OBJ"));
    }
    crate::validate(mesh)?;
    let (triangulation, normals) = crate::shading::triangulate_with_corner_normals(mesh)?;

    let mut slots: BTreeMap<VertexId, usize> = BTreeMap::new();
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
    let mut corner_lookup: BTreeMap<VertexId, usize> = BTreeMap::new();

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
        let corner_index = |v_slot: u32, map: &BTreeMap<VertexId, usize>| -> usize {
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

/// Export a validated [`PolyMesh`] to a Wavefront `.obj` file on disk, returning the number of
/// UTF-8 bytes written.
pub fn write_obj(
    mesh: &PolyMesh,
    materials: &BTreeMap<u32, crate::game::export::Material>,
    path: impl AsRef<std::path::Path>,
) -> Result<usize, crate::ModelError> {
    let text = mesh_to_obj_string(mesh, materials)?;
    std::fs::write(path.as_ref(), &text)
        .map_err(|e| crate::invalid(format!("failed to write OBJ file: {e}")))?;
    Ok(text.len())
}

#[cfg(test)]
mod export_tests {
    use super::*;
    use crate::{Operation, Primitive, evaluate_reference, plan};

    #[test]
    fn mesh_to_obj_string_roundtrips_box_and_material_names() {
        let mesh = evaluate_reference(
            &plan(
                &PolyMesh::default(),
                &Operation::Primitive(Primitive::Box {
                    size: [2.0, 1.0, 3.0],
                }),
            )
            .unwrap(),
        )
        .unwrap();
        let mut materials = BTreeMap::new();
        materials.insert(
            0,
            crate::game::export::Material {
                name: Some("hull_steel".into()),
                ..Default::default()
            },
        );
        let obj = mesh_to_obj_string(&mesh, &materials).unwrap();
        assert!(obj.contains("usemtl hull_steel\n"));
        let imported = import_obj(&obj, &ImportOptions::default(), 1).unwrap();
        assert_eq!(imported.mesh.vertices.len(), mesh.vertices.len());
        assert_eq!(imported.mesh.faces.len(), mesh.faces.len());
        assert!(mesh_to_obj_string(&PolyMesh::default(), &materials).is_err());
    }
}
