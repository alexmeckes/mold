//! Compact deduplicated binary native checkpoints.
//!
//! Format (`GEOMBIN1`, version 1):
//! - `magic`: `[u8; 8]` = `b"GEOMBIN1"`
//! - `version`: `u32` LE = `1`
//! - `mesh_count`: `u32` LE
//! - `mesh_pool`: `mesh_count` back-to-back little-endian encoded `PolyMesh` entries
//! - `metadata_len`: `u32` LE
//! - `metadata_json`: compact UTF-8 JSON for `BinaryCheckpoint` referencing pool indices
//! - `checksum`: `u64` LE FNV-1a64 over all preceding bytes

use super::{
    Checkpoint, Command, CommitReceipt, Content, DimensionTarget, Document, DocumentError, Entry,
    HistoryEntry, MAX_FILE_BYTES, NEXT_DOCUMENT, Request, Result, Selection, components, native,
    program,
};
use mesh_model::{
    EdgeId, FaceId, FaceShading, PolyEdge, PolyFace, PolyMesh, QuadDiagonal, VertexId,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    io::{Read, Write},
    path::Path,
    sync::{Arc, atomic::Ordering},
};

const MAGIC: &[u8; 8] = b"GEOMBIN1";
const VERSION: u32 = 1;
const HEADER_LEN: usize = 8 + 4 + 4; // magic + version + mesh_count
const MIN_CHECKPOINT_BYTES: usize = HEADER_LEN + 4 + 8; // header + metadata_len + checksum
const FNV_OFFSET_BASIS: u64 = 0xcbf29ce484222325;
const FNV_PRIME: u64 = 0x100000001b3;

/// Summary of a deduplicated binary checkpoint encoding.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BinaryCheckpointReport {
    pub bytes: u64,
    pub unique_meshes: usize,
    pub document_id: String,
    pub revision: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BinaryProgramState {
    definition: program::Program,
    base_mesh: u32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BinaryContent {
    #[serde(default)]
    components: BTreeMap<String, components::ComponentSelection>,
    #[serde(default)]
    program: Option<BinaryProgramState>,
    mesh: u32,
    selections: BTreeMap<String, Selection>,
    outputs: BTreeMap<String, Selection>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BinaryEntry {
    before: BinaryContent,
    after: BinaryContent,
    commands: Vec<Command>,
    receipt: CommitReceipt,
    operation_version: u32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BinaryCheckpoint {
    document_id: String,
    schema: u32,
    capabilities: Vec<String>,
    revision: u64,
    next_id: u64,
    content: BinaryContent,
    history: Vec<BinaryEntry>,
    cursor: usize,
    requests: BTreeMap<String, Request>,
    #[serde(default)]
    retired_requests: BTreeSet<String>,
    #[serde(default)]
    history_base_revision: Option<u64>,
    #[serde(default)]
    dimension_target: Option<DimensionTarget>,
}

fn is_empty_map<K, V>(map: &&BTreeMap<K, V>) -> bool {
    map.is_empty()
}

fn is_empty_set<T>(set: &&BTreeSet<T>) -> bool {
    set.is_empty()
}

#[derive(Serialize)]
struct BinaryProgramStateRef<'a> {
    definition: &'a program::Program,
    base_mesh: u32,
}

#[derive(Serialize)]
struct BinaryContentRef<'a> {
    #[serde(skip_serializing_if = "is_empty_map")]
    components: &'a BTreeMap<String, components::ComponentSelection>,
    #[serde(skip_serializing_if = "Option::is_none")]
    program: Option<BinaryProgramStateRef<'a>>,
    mesh: u32,
    selections: &'a BTreeMap<String, Selection>,
    outputs: &'a BTreeMap<String, Selection>,
}

#[derive(Serialize)]
struct BinaryEntryRef<'a> {
    before: BinaryContentRef<'a>,
    after: BinaryContentRef<'a>,
    commands: &'a [Command],
    receipt: &'a CommitReceipt,
    operation_version: u32,
}

#[derive(Serialize)]
struct BinaryCheckpointRef<'a> {
    document_id: &'a str,
    schema: u32,
    capabilities: &'a [String],
    revision: u64,
    next_id: u64,
    content: BinaryContentRef<'a>,
    history: Vec<BinaryEntryRef<'a>>,
    cursor: usize,
    requests: &'a BTreeMap<String, Request>,
    #[serde(skip_serializing_if = "is_empty_set")]
    retired_requests: &'a BTreeSet<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    history_base_revision: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    dimension_target: Option<&'a DimensionTarget>,
}

fn fnv1a64_bytes(bytes: &[u8]) -> u64 {
    let mut hash = FNV_OFFSET_BASIS;
    for &b in bytes {
        hash = (hash ^ u64::from(b)).wrapping_mul(FNV_PRIME);
    }
    hash
}

fn to_u32_len(len: usize, label: &str) -> Result<u32> {
    u32::try_from(len)
        .map_err(|_| DocumentError::Invalid(format!("binary checkpoint {label} exceeds u32 bound")))
}

#[inline]
fn u32_le(s: &[u8]) -> u32 {
    u32::from_le_bytes([s[0], s[1], s[2], s[3]])
}

#[inline]
fn u64_le(s: &[u8]) -> u64 {
    u64::from_le_bytes([s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7]])
}

#[inline]
fn f32_le(s: &[u8]) -> f32 {
    f32::from_bits(u32_le(s))
}

fn push_u32(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_le_bytes());
}

fn push_u64(out: &mut Vec<u8>, v: u64) {
    out.extend_from_slice(&v.to_le_bytes());
}

fn encode_mesh(mesh: &PolyMesh, out: &mut Vec<u8>) -> Result<()> {
    let estimated = 28usize
        .saturating_add(mesh.vertices.len().saturating_mul(20))
        .saturating_add(mesh.edges.len().saturating_mul(29))
        .saturating_add(mesh.faces.len().saturating_mul(48));
    out.reserve(estimated);
    push_u64(out, mesh.next_id);

    // Vertices: (VertexId.0: u64, [f32::to_bits(); 3])
    push_u32(out, to_u32_len(mesh.vertices.len(), "vertex count")?);
    for (&id, pos) in &mesh.vertices {
        push_u64(out, id.0);
        for coord in pos {
            push_u32(out, coord.to_bits());
        }
    }

    // Faces
    push_u32(out, to_u32_len(mesh.faces.len(), "face count")?);
    for (&id, face) in &mesh.faces {
        push_u64(out, id.0);
        push_u32(out, face.material);
        let shading = match face.shading {
            FaceShading::Flat => 0u8,
            FaceShading::Smooth => 1u8,
        };
        out.push(shading);
        let quad_diagonal = match face.quad_diagonal {
            None => 0u8,
            Some(QuadDiagonal::ZeroTwo) => 1u8,
            Some(QuadDiagonal::OneThree) => 2u8,
        };
        out.push(quad_diagonal);

        push_u32(out, to_u32_len(face.vertices.len(), "face vertex count")?);
        for &vid in &face.vertices {
            push_u64(out, vid.0);
        }

        push_u32(
            out,
            to_u32_len(face.corner_uvs.len(), "face corner_uv count")?,
        );
        for uv in &face.corner_uvs {
            push_u32(out, uv[0].to_bits());
            push_u32(out, uv[1].to_bits());
        }

        push_u32(
            out,
            to_u32_len(face.hole_starts.len(), "face hole_starts count")?,
        );
        for &start in &face.hole_starts {
            push_u32(out, start);
        }

        push_u32(
            out,
            to_u32_len(face.hole_names.len(), "face hole_names count")?,
        );
        for name in &face.hole_names {
            let bytes = name.as_bytes();
            push_u32(out, to_u32_len(bytes.len(), "hole name length")?);
            out.extend_from_slice(bytes);
        }
    }

    // Edges: (EdgeId.0: u64, [v0, v1]: [u64; 2], crease: u32, seam: u8)
    push_u32(out, to_u32_len(mesh.edges.len(), "edge count")?);
    for (&id, edge) in &mesh.edges {
        push_u64(out, id.0);
        push_u64(out, edge.vertices[0].0);
        push_u64(out, edge.vertices[1].0);
        push_u32(out, edge.crease.to_bits());
        out.push(u8::from(edge.seam));
    }

    // Game attributes: uv1 & colors
    push_u32(
        out,
        to_u32_len(mesh.game_attributes.uv1.len(), "uv1 face count")?,
    );
    for (&face_id, uvs) in &mesh.game_attributes.uv1 {
        push_u64(out, face_id.0);
        push_u32(out, to_u32_len(uvs.len(), "uv1 corner count")?);
        for uv in uvs {
            push_u32(out, uv[0].to_bits());
            push_u32(out, uv[1].to_bits());
        }
    }

    push_u32(
        out,
        to_u32_len(mesh.game_attributes.colors.len(), "color face count")?,
    );
    for (&face_id, colors) in &mesh.game_attributes.colors {
        push_u64(out, face_id.0);
        push_u32(out, to_u32_len(colors.len(), "color corner count")?);
        for rgba in colors {
            for channel in rgba {
                push_u32(out, channel.to_bits());
            }
        }
    }

    Ok(())
}

type MeshShape = (u64, usize, usize, usize, usize, usize);

fn mesh_shape(mesh: &PolyMesh) -> MeshShape {
    (
        mesh.next_id,
        mesh.vertices.len(),
        mesh.faces.len(),
        mesh.edges.len(),
        mesh.game_attributes.uv1.len(),
        mesh.game_attributes.colors.len(),
    )
}

fn mesh_bit_eq(a: &PolyMesh, b: &PolyMesh) -> bool {
    if std::ptr::eq(a, b) {
        return true;
    }
    a.next_id == b.next_id
        && a.vertices.len() == b.vertices.len()
        && a.faces.len() == b.faces.len()
        && a.edges.len() == b.edges.len()
        && a.game_attributes.uv1.len() == b.game_attributes.uv1.len()
        && a.game_attributes.colors.len() == b.game_attributes.colors.len()
        && a.vertices
            .iter()
            .zip(&b.vertices)
            .all(|((ka, pa), (kb, pb))| ka == kb && pa.map(f32::to_bits) == pb.map(f32::to_bits))
        && a.edges.iter().zip(&b.edges).all(|((ka, ea), (kb, eb))| {
            ka == kb
                && ea.vertices == eb.vertices
                && ea.seam == eb.seam
                && ea.crease.to_bits() == eb.crease.to_bits()
        })
        && a.faces.iter().zip(&b.faces).all(|((ka, fa), (kb, fb))| {
            ka == kb
                && fa.material == fb.material
                && fa.shading == fb.shading
                && fa.quad_diagonal == fb.quad_diagonal
                && fa.vertices == fb.vertices
                && fa.hole_starts == fb.hole_starts
                && fa.hole_names == fb.hole_names
                && fa.corner_uvs.len() == fb.corner_uvs.len()
                && fa
                    .corner_uvs
                    .iter()
                    .zip(&fb.corner_uvs)
                    .all(|(u, v)| u.map(f32::to_bits) == v.map(f32::to_bits))
        })
        && a.game_attributes
            .uv1
            .iter()
            .zip(&b.game_attributes.uv1)
            .all(|((ka, va), (kb, vb))| {
                ka == kb
                    && va.len() == vb.len()
                    && va
                        .iter()
                        .zip(vb)
                        .all(|(u, v)| u.map(f32::to_bits) == v.map(f32::to_bits))
            })
        && a.game_attributes
            .colors
            .iter()
            .zip(&b.game_attributes.colors)
            .all(|((ka, va), (kb, vb))| {
                ka == kb
                    && va.len() == vb.len()
                    && va
                        .iter()
                        .zip(vb)
                        .all(|(x, y)| x.map(f32::to_bits) == y.map(f32::to_bits))
            })
}

struct MeshPool<'a> {
    data: Vec<u8>,
    ranges: Vec<(usize, usize)>,
    meshes: Vec<&'a PolyMesh>,
    last_idx: Option<u32>,
    by_shape: HashMap<MeshShape, Vec<u32>>,
    buckets: HashMap<u64, Vec<u32>>,
}

impl<'a> MeshPool<'a> {
    fn new() -> Self {
        Self {
            data: Vec::new(),
            ranges: Vec::new(),
            meshes: Vec::new(),
            last_idx: None,
            by_shape: HashMap::new(),
            buckets: HashMap::new(),
        }
    }

    fn intern(&mut self, mesh: &'a PolyMesh) -> Result<u32> {
        if let Some(idx) = self.last_idx
            && mesh_bit_eq(self.meshes[idx as usize], mesh)
        {
            return Ok(idx);
        }
        let shape = mesh_shape(mesh);
        if let Some(candidates) = self.by_shape.get(&shape) {
            for &idx in candidates.iter().rev().take(4) {
                if self.last_idx != Some(idx) && mesh_bit_eq(self.meshes[idx as usize], mesh) {
                    self.last_idx = Some(idx);
                    return Ok(idx);
                }
            }
            if let Some(&first_idx) = candidates.first()
                && candidates.len() > 4
                && self.last_idx != Some(first_idx)
                && mesh_bit_eq(self.meshes[first_idx as usize], mesh)
            {
                self.last_idx = Some(first_idx);
                return Ok(first_idx);
            }
        }

        let start = self.data.len();
        encode_mesh(mesh, &mut self.data)?;
        let encoded = &self.data[start..];
        let hash = fnv1a64_bytes(encoded);
        if let Some(indices) = self.buckets.get(&hash) {
            for &idx in indices {
                let (s, e) = self.ranges[idx as usize];
                if &self.data[s..e] == encoded {
                    self.data.truncate(start);
                    self.last_idx = Some(idx);
                    return Ok(idx);
                }
            }
        }
        if self.data.len() as u64 > MAX_FILE_BYTES {
            return Err(DocumentError::Invalid(
                "checkpoint exceeds 64 MiB bound".into(),
            ));
        }
        let idx = to_u32_len(self.ranges.len(), "mesh pool count")?;
        self.ranges.push((start, self.data.len()));
        self.meshes.push(mesh);
        self.by_shape.entry(shape).or_default().push(idx);
        self.buckets.entry(hash).or_default().push(idx);
        self.last_idx = Some(idx);
        Ok(idx)
    }

    fn len(&self) -> usize {
        self.ranges.len()
    }
}

struct Reader<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn new(bytes: &'a [u8], start: usize) -> Self {
        Self { bytes, pos: start }
    }

    fn remaining(&self) -> usize {
        self.bytes.len().saturating_sub(self.pos)
    }

    fn read_bytes(&mut self, len: usize) -> Result<&'a [u8]> {
        let end = self
            .pos
            .checked_add(len)
            .filter(|&e| e <= self.bytes.len())
            .ok_or_else(|| DocumentError::Invalid("truncated binary checkpoint".into()))?;
        let slice = &self.bytes[self.pos..end];
        self.pos = end;
        Ok(slice)
    }

    fn read_checked_slice(&mut self, count: usize, elem_bytes: usize) -> Result<&'a [u8]> {
        let total = count
            .checked_mul(elem_bytes)
            .ok_or_else(|| DocumentError::Invalid("truncated binary checkpoint".into()))?;
        self.read_bytes(total)
    }

    fn read_u32(&mut self) -> Result<u32> {
        Ok(u32_le(self.read_bytes(4)?))
    }

    fn read_u64(&mut self) -> Result<u64> {
        Ok(u64_le(self.read_bytes(8)?))
    }

    fn check_count(&self, count: usize, min_bytes_per_item: usize) -> Result<()> {
        let required = count
            .checked_mul(min_bytes_per_item)
            .ok_or_else(|| DocumentError::Invalid("truncated binary checkpoint".into()))?;
        if required > self.remaining() {
            return Err(DocumentError::Invalid("truncated binary checkpoint".into()));
        }
        Ok(())
    }
}

fn decode_mesh(r: &mut Reader<'_>) -> Result<PolyMesh> {
    let next_id = r.read_u64()?;

    // Vertices: each is 8 + 12 = 20 bytes
    let vertex_count = r.read_u32()? as usize;
    let vertex_bytes = r.read_checked_slice(vertex_count, 20)?;
    let mut vertices = BTreeMap::new();
    for chunk in vertex_bytes.as_chunks::<20>().0 {
        let id = VertexId(u64_le(&chunk[0..8]));
        let pos = [
            f32_le(&chunk[8..12]),
            f32_le(&chunk[12..16]),
            f32_le(&chunk[16..20]),
        ];
        if vertices.insert(id, pos).is_some() {
            return Err(DocumentError::Invalid(
                "duplicate vertex ID in binary checkpoint".into(),
            ));
        }
    }

    // Faces: each is at least 8 + 4 + 1 + 1 + 4 + 4 + 4 + 4 = 30 bytes
    let face_count = r.read_u32()? as usize;
    r.check_count(face_count, 30)?;
    let mut faces = BTreeMap::new();
    for _ in 0..face_count {
        let hdr = r.read_bytes(14)?;
        let id = FaceId(u64_le(&hdr[0..8]));
        let material = u32_le(&hdr[8..12]);
        let shading = match hdr[12] {
            0 => FaceShading::Flat,
            1 => FaceShading::Smooth,
            _ => {
                return Err(DocumentError::Invalid(
                    "invalid face shading discriminant in binary checkpoint".into(),
                ));
            }
        };
        let quad_diagonal = match hdr[13] {
            0 => None,
            1 => Some(QuadDiagonal::ZeroTwo),
            2 => Some(QuadDiagonal::OneThree),
            _ => {
                return Err(DocumentError::Invalid(
                    "invalid quad diagonal discriminant in binary checkpoint".into(),
                ));
            }
        };

        let v_count = r.read_u32()? as usize;
        let v_bytes = r.read_checked_slice(v_count, 8)?;
        let mut face_vertices = Vec::with_capacity(v_count);
        for chunk in v_bytes.as_chunks::<8>().0 {
            face_vertices.push(VertexId(u64_le(chunk)));
        }

        let uv_count = r.read_u32()? as usize;
        let uv_bytes = r.read_checked_slice(uv_count, 8)?;
        let mut corner_uvs = Vec::with_capacity(uv_count);
        for chunk in uv_bytes.as_chunks::<8>().0 {
            corner_uvs.push([f32_le(&chunk[0..4]), f32_le(&chunk[4..8])]);
        }

        let hole_start_count = r.read_u32()? as usize;
        let hs_bytes = r.read_checked_slice(hole_start_count, 4)?;
        let mut hole_starts = Vec::with_capacity(hole_start_count);
        for chunk in hs_bytes.as_chunks::<4>().0 {
            hole_starts.push(u32_le(chunk));
        }

        let hole_name_count = r.read_u32()? as usize;
        r.check_count(hole_name_count, 4)?;
        let mut hole_names = Vec::with_capacity(hole_name_count);
        for _ in 0..hole_name_count {
            let len = r.read_u32()? as usize;
            let raw = r.read_bytes(len)?;
            let name = std::str::from_utf8(raw).map_err(|_| {
                DocumentError::Invalid("invalid UTF-8 hole name in binary checkpoint".into())
            })?;
            hole_names.push(name.to_owned());
        }

        let face = PolyFace {
            quad_diagonal,
            shading,
            vertices: face_vertices,
            corner_uvs,
            material,
            hole_starts,
            hole_names,
        };
        if faces.insert(id, face).is_some() {
            return Err(DocumentError::Invalid(
                "duplicate face ID in binary checkpoint".into(),
            ));
        }
    }

    // Edges: each is 8 + 8 + 8 + 4 + 1 = 29 bytes
    let edge_count = r.read_u32()? as usize;
    let edge_bytes = r.read_checked_slice(edge_count, 29)?;
    let mut edges = BTreeMap::new();
    for chunk in edge_bytes.as_chunks::<29>().0 {
        let id = EdgeId(u64_le(&chunk[0..8]));
        let v0 = VertexId(u64_le(&chunk[8..16]));
        let v1 = VertexId(u64_le(&chunk[16..24]));
        let crease = f32_le(&chunk[24..28]);
        let seam = match chunk[28] {
            0 => false,
            1 => true,
            _ => {
                return Err(DocumentError::Invalid(
                    "invalid edge seam flag in binary checkpoint".into(),
                ));
            }
        };
        let edge = PolyEdge {
            vertices: [v0, v1],
            seam,
            crease,
        };
        if edges.insert(id, edge).is_some() {
            return Err(DocumentError::Invalid(
                "duplicate edge ID in binary checkpoint".into(),
            ));
        }
    }

    // Game attributes: uv1 (at least 12 bytes per face entry)
    let uv1_face_count = r.read_u32()? as usize;
    r.check_count(uv1_face_count, 12)?;
    let mut uv1 = BTreeMap::new();
    for _ in 0..uv1_face_count {
        let face_id = FaceId(r.read_u64()?);
        let corner_count = r.read_u32()? as usize;
        let corner_bytes = r.read_checked_slice(corner_count, 8)?;
        let mut corners = Vec::with_capacity(corner_count);
        for chunk in corner_bytes.as_chunks::<8>().0 {
            corners.push([f32_le(&chunk[0..4]), f32_le(&chunk[4..8])]);
        }
        if uv1.insert(face_id, corners).is_some() {
            return Err(DocumentError::Invalid(
                "duplicate uv1 face ID in binary checkpoint".into(),
            ));
        }
    }

    // Game attributes: colors (at least 12 bytes per face entry)
    let color_face_count = r.read_u32()? as usize;
    r.check_count(color_face_count, 12)?;
    let mut colors = BTreeMap::new();
    for _ in 0..color_face_count {
        let face_id = FaceId(r.read_u64()?);
        let corner_count = r.read_u32()? as usize;
        let corner_bytes = r.read_checked_slice(corner_count, 16)?;
        let mut corners = Vec::with_capacity(corner_count);
        for chunk in corner_bytes.as_chunks::<16>().0 {
            corners.push([
                f32_le(&chunk[0..4]),
                f32_le(&chunk[4..8]),
                f32_le(&chunk[8..12]),
                f32_le(&chunk[12..16]),
            ]);
        }
        if colors.insert(face_id, corners).is_some() {
            return Err(DocumentError::Invalid(
                "duplicate color face ID in binary checkpoint".into(),
            ));
        }
    }

    Ok(PolyMesh {
        game_attributes: mesh_model::game::Attributes { colors, uv1 },
        vertices,
        faces,
        edges,
        next_id,
    })
}

fn pack_content_ref<'a>(
    content: &'a Content,
    pool: &mut MeshPool<'a>,
) -> Result<BinaryContentRef<'a>> {
    let mesh = pool.intern(&content.mesh)?;
    let program = match &content.program {
        Some(p) => Some(BinaryProgramStateRef {
            definition: &p.definition,
            base_mesh: pool.intern(&p.base)?,
        }),
        None => None,
    };
    Ok(BinaryContentRef {
        components: &content.components,
        program,
        mesh,
        selections: &content.selections,
        outputs: &content.outputs,
    })
}

fn unpack_content(content: BinaryContent, pool: &[PolyMesh]) -> Result<Content> {
    let lookup = |idx: u32| -> Result<PolyMesh> {
        pool.get(idx as usize).cloned().ok_or_else(|| {
            DocumentError::Invalid("binary checkpoint mesh pool index out of range".into())
        })
    };
    let mesh = lookup(content.mesh)?;
    let program = match content.program {
        Some(p) => Some(program::ProgramState {
            definition: p.definition,
            base: lookup(p.base_mesh)?,
        }),
        None => None,
    };
    Ok(Content {
        components: content.components,
        program,
        mesh,
        selections: content.selections,
        outputs: content.outputs,
    })
}

fn write_binary_atomic(bytes: &[u8], path: &Path) -> Result<()> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let name = path
        .file_name()
        .ok_or_else(|| DocumentError::Invalid("missing checkpoint filename".into()))?
        .to_string_lossy();
    let temp = parent.join(format!(
        ".{name}.{}.{}.tmp",
        std::process::id(),
        NEXT_DOCUMENT.fetch_add(1, Ordering::Relaxed)
    ));
    let result = (|| -> Result<()> {
        let mut f = std::fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&temp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&temp, path)?;
        #[cfg(not(windows))]
        std::fs::File::open(parent)?.sync_all()?;
        Ok(())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(temp);
    }
    result
}

impl Document {
    /// Encode this validated document into the deduplicated `GEOMBIN1` binary checkpoint format.
    pub fn to_binary(&self) -> Result<(Vec<u8>, BinaryCheckpointReport)> {
        mesh_model::spatial::with_intersection_audit_reuse(|| {
            self.remember_published_meshes();
            self.check()?;

            let mut pool = MeshPool::new();
            let content = pack_content_ref(&self.state.content, &mut pool)?;
            let mut history = Vec::with_capacity(self.state.history.len());
            for entry in &self.state.history {
                history.push(BinaryEntryRef {
                    before: pack_content_ref(&entry.before, &mut pool)?,
                    after: pack_content_ref(&entry.after, &mut pool)?,
                    commands: &entry.commands,
                    receipt: &entry.receipt,
                    operation_version: entry.operation_version,
                });
            }

            let metadata = BinaryCheckpointRef {
                document_id: &self.state.document_id,
                schema: self.state.schema,
                capabilities: &self.state.capabilities,
                revision: self.state.revision,
                next_id: self.state.next_id,
                content,
                history,
                cursor: self.state.cursor,
                requests: &self.state.requests,
                retired_requests: &self.state.retired_requests,
                history_base_revision: self.state.history_base_revision,
                dimension_target: self.state.dimension_target.as_ref(),
            };
            let metadata_json = serde_json::to_vec(&metadata)?;
            let metadata_len = to_u32_len(metadata_json.len(), "metadata length")?;
            let unique_meshes = pool.len();
            let mesh_count = to_u32_len(unique_meshes, "mesh pool count")?;

            let total_len = HEADER_LEN + pool.data.len() + 4 + metadata_json.len() + 8;
            if total_len as u64 > MAX_FILE_BYTES {
                return Err(DocumentError::Invalid(
                    "checkpoint exceeds 64 MiB bound".into(),
                ));
            }

            let mut out = Vec::with_capacity(total_len);
            out.extend_from_slice(MAGIC);
            push_u32(&mut out, VERSION);
            push_u32(&mut out, mesh_count);
            out.extend_from_slice(&pool.data);
            push_u32(&mut out, metadata_len);
            out.extend_from_slice(&metadata_json);
            let checksum = fnv1a64_bytes(&out);
            push_u64(&mut out, checksum);

            let report = BinaryCheckpointReport {
                bytes: out.len() as u64,
                unique_meshes,
                document_id: self.state.document_id.clone(),
                revision: self.state.revision,
            };
            Ok((out, report))
        })
    }

    /// Decode and fully validate a `GEOMBIN1` binary checkpoint.
    pub fn from_binary(bytes: &[u8]) -> Result<Self> {
        mesh_model::spatial::with_intersection_audit_reuse(|| {
            if bytes.len() as u64 > MAX_FILE_BYTES {
                return Err(DocumentError::Invalid(
                    "checkpoint exceeds 64 MiB bound".into(),
                ));
            }
            if bytes.len() < MIN_CHECKPOINT_BYTES {
                return Err(DocumentError::Invalid("truncated binary checkpoint".into()));
            }
            if &bytes[0..8] != MAGIC {
                return Err(DocumentError::Invalid(
                    "binary checkpoint magic mismatch".into(),
                ));
            }
            let version = u32_le(&bytes[8..12]);
            if version != VERSION {
                return Err(DocumentError::Invalid(format!(
                    "unsupported binary checkpoint version {version}"
                )));
            }

            let (payload, checksum_bytes) = bytes.split_at(bytes.len() - 8);
            let expected_checksum = u64_le(checksum_bytes);
            if fnv1a64_bytes(payload) != expected_checksum {
                return Err(DocumentError::Invalid(
                    "binary checkpoint integrity checksum mismatch".into(),
                ));
            }

            let mut reader = Reader::new(payload, 12);
            let mesh_count = reader.read_u32()? as usize;
            // Minimum encoded size of an empty PolyMesh: 8 (next_id) + 5 * 4 (map counts) = 28 bytes.
            reader.check_count(mesh_count, 28)?;
            let mut pool = Vec::with_capacity(mesh_count);
            for _ in 0..mesh_count {
                pool.push(decode_mesh(&mut reader)?);
            }

            let metadata_len = reader.read_u32()? as usize;
            let metadata_bytes = reader.read_bytes(metadata_len)?;
            if reader.remaining() != 0 {
                return Err(DocumentError::Invalid(
                    "trailing bytes in binary checkpoint".into(),
                ));
            }

            let meta: BinaryCheckpoint = serde_json::from_slice(metadata_bytes)?;
            let content = unpack_content(meta.content, &pool)?;
            let mut history = Vec::with_capacity(meta.history.len());
            for entry in meta.history {
                history.push(HistoryEntry(Arc::new(Entry {
                    before: unpack_content(entry.before, &pool)?,
                    after: unpack_content(entry.after, &pool)?,
                    commands: entry.commands,
                    receipt: entry.receipt,
                    operation_version: entry.operation_version,
                })));
            }

            let mut state = Checkpoint {
                document_id: meta.document_id,
                schema: meta.schema,
                capabilities: meta.capabilities,
                revision: meta.revision,
                next_id: meta.next_id,
                content,
                history,
                cursor: meta.cursor,
                requests: meta.requests,
                retired_requests: meta.retired_requests,
                history_base_revision: meta.history_base_revision,
                dimension_target: meta.dimension_target,
            };
            native::migrate_capabilities(&mut state)?;
            for mesh in &pool {
                mesh_model::validate(mesh).map_err(DocumentError::Model)?;
                mesh_model::spatial::remember_validated_mesh(mesh);
            }
            drop(pool);
            let doc = Self {
                identity: NEXT_DOCUMENT.fetch_add(1, Ordering::Relaxed),
                query_index: Default::default(),
                state,
            };
            doc.check_with_validated_meshes()?;
            Ok(doc)
        })
    }

    /// Atomically save this document in the deduplicated `GEOMBIN1` binary checkpoint format.
    pub fn save_binary(&self, path: impl AsRef<Path>) -> Result<BinaryCheckpointReport> {
        let (bytes, report) = self.to_binary()?;
        write_binary_atomic(&bytes, path.as_ref())?;
        Ok(report)
    }

    /// Load and validate a `GEOMBIN1` binary checkpoint with symlink and 64 MiB bounds checks.
    pub fn load_binary(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        let meta = std::fs::symlink_metadata(path)?;
        if meta.file_type().is_symlink() {
            return Err(DocumentError::Invalid(
                "binary checkpoint path must not be a symlink".into(),
            ));
        }
        if !meta.file_type().is_file() {
            return Err(DocumentError::Invalid(
                "binary checkpoint path must be a regular file".into(),
            ));
        }
        if meta.len() > MAX_FILE_BYTES {
            return Err(DocumentError::Invalid(
                "checkpoint exceeds 64 MiB bound".into(),
            ));
        }
        let file = std::fs::File::open(path)?;
        let mut buf = Vec::with_capacity(meta.len() as usize);
        file.take(MAX_FILE_BYTES + 1).read_to_end(&mut buf)?;
        if buf.len() as u64 > MAX_FILE_BYTES {
            return Err(DocumentError::Invalid(
                "checkpoint exceeds 64 MiB bound".into(),
            ));
        }
        Self::from_binary(&buf)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mesh_model::{Operation, OperationPlan, Primitive};

    struct ReferenceExecutor;
    impl crate::Executor for ReferenceExecutor {
        fn backend_name(&self) -> &str {
            "binary-checkpoint-reference"
        }
        fn execute(&mut self, plan: &OperationPlan) -> std::result::Result<PolyMesh, String> {
            mesh_model::evaluate_reference(plan).map_err(|e| e.to_string())
        }
    }

    fn temp_checkpoint_path(tag: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!(
            "mesh_doc_binary_{tag}_{}_{}.geombin",
            std::process::id(),
            NEXT_DOCUMENT.fetch_add(1, Ordering::Relaxed)
        ))
    }

    #[test]
    fn binary_roundtrip_bit_exact_with_history_selections_outputs_program_and_game_attributes() {
        let mut exec = ReferenceExecutor;

        // Start on an empty mesh, define a parameterized program, and update parameters so
        // ProgramState (with program.base) and outputs are exercised in both content & history.
        let mut doc = Document::new(PolyMesh::default()).unwrap();
        let program_def = program::Program {
            version: 1,
            parameters: BTreeMap::from([(
                "w".into(),
                program::Parameter {
                    value: 1.5,
                    min: 0.5,
                    max: 4.0,
                },
            )]),
            steps: vec![program::Step {
                name: "body".into(),
                action: program::Action::Box {
                    size: [
                        program::Scalar::Parameter(program::ParameterRef {
                            parameter: "w".into(),
                            scale: 1.0,
                            offset: 0.0,
                        }),
                        program::Scalar::Literal(2.0),
                        program::Scalar::Literal(2.0),
                    ],
                },
            }],
        };
        doc.apply_commands(
            "req-program",
            vec![Command::DefineProgram {
                program: program_def,
            }],
            &mut exec,
        )
        .unwrap();
        doc.apply_commands(
            "req-param",
            vec![Command::SetParameters {
                values: BTreeMap::from([("w".into(), 2.5)]),
            }],
            &mut exec,
        )
        .unwrap();

        // Roundtrip while program is active in content.program & history.
        assert!(doc.content().program.is_some());
        assert!(!doc.content().outputs.is_empty());
        let (prog_bytes, prog_report) = doc.to_binary().unwrap();
        assert_eq!(prog_report.bytes, prog_bytes.len() as u64);
        let loaded_prog = Document::from_binary(&prog_bytes).unwrap();
        assert!(loaded_prog.state == doc.state);
        assert_eq!(
            loaded_prog.to_compact_json().unwrap(),
            doc.to_compact_json().unwrap()
        );

        // Bake program and author selections, shading, quad_diagonal, edge seam/crease,
        // and game_attributes (colors + uv1) on top.
        doc.apply_commands("req-bake", vec![Command::BakeProgram {}], &mut exec)
            .unwrap();
        let all_faces: Vec<FaceId> = doc.mesh().faces.keys().copied().collect();
        let first_face = all_faces[0];
        let first_edge = *doc.mesh().edges.keys().next().unwrap();
        doc.apply_commands(
            "req-attrs",
            vec![
                Command::SetSelection {
                    name: "primary".into(),
                    selection: Selection::faces([first_face]),
                },
                Command::Operation {
                    operation: Operation::SetFaceShading {
                        faces: vec![first_face],
                        shading: FaceShading::Smooth,
                    },
                    output_prefix: None,
                },
                Command::Operation {
                    operation: Operation::SetQuadDiagonal {
                        faces: vec![first_face],
                        diagonal: Some(QuadDiagonal::OneThree),
                    },
                    output_prefix: None,
                },
                Command::Operation {
                    operation: Operation::SetEdgeAttributes {
                        edges: vec![first_edge],
                        seam: true,
                        crease: 0.75,
                    },
                    output_prefix: None,
                },
                Command::Operation {
                    operation: Operation::Game(mesh_model::game::GameOperation::Edit {
                        faces: all_faces.clone(),
                        edit: mesh_model::game::Edit::SetColors {
                            rgba: [0.25, 0.5, 0.75, 1.0],
                        },
                    }),
                    output_prefix: None,
                },
                Command::Operation {
                    operation: Operation::Game(mesh_model::game::GameOperation::Edit {
                        faces: all_faces,
                        edit: mesh_model::game::Edit::ProjectUv {
                            projection: mesh_model::game::Projection::Box { scale: 1.0 },
                            channel: 1,
                        },
                    }),
                    output_prefix: None,
                },
            ],
            &mut exec,
        )
        .unwrap();

        // Confirm content carries game_attributes (colors + uv1), selections, outputs,
        // and history retains ProgramState entries.
        assert!(!doc.mesh().game_attributes.colors.is_empty());
        assert!(!doc.mesh().game_attributes.uv1.is_empty());
        assert!(!doc.content().selections.is_empty());
        assert!(!doc.content().outputs.is_empty());
        assert!(doc.state.history.iter().any(|e| e.after.program.is_some()));

        let (bytes, report) = doc.to_binary().unwrap();
        assert_eq!(report.bytes, bytes.len() as u64);
        assert_eq!(report.document_id, doc.id());
        assert_eq!(report.revision, doc.revision());
        assert!(report.unique_meshes > 0);

        let loaded = Document::from_binary(&bytes).unwrap();
        assert!(loaded.state == doc.state);
        assert_eq!(
            loaded.to_compact_json().unwrap(),
            doc.to_compact_json().unwrap()
        );

        // File roundtrip via save_binary / load_binary
        let path = temp_checkpoint_path("roundtrip");
        let saved_report = doc.save_binary(&path).unwrap();
        assert_eq!(saved_report, report);
        let loaded_from_file = Document::load_binary(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        assert!(loaded_from_file.state == doc.state);
        assert_eq!(
            loaded_from_file.to_compact_json().unwrap(),
            doc.to_compact_json().unwrap()
        );
    }

    #[test]
    fn binary_checkpoint_deduplicates_meshes_and_beats_compact_json_size() {
        let mut exec = ReferenceExecutor;
        let mut doc = Document::new(PolyMesh::default()).unwrap();
        // Start with a moderately detailed sphere so mesh geometry dominates JSON size.
        doc.apply(
            "req-sphere",
            vec![Operation::Primitive(Primitive::Sphere {
                radius: 2.0,
                segments: 24,
                rings: 12,
            })],
            &mut exec,
        )
        .unwrap();

        let first_face = *doc.mesh().faces.keys().next().unwrap();
        let all_faces: Vec<FaceId> = doc.mesh().faces.keys().copied().collect();

        // 5 additional history steps touching only materials & selection metadata.
        doc.apply_commands(
            "step-1",
            vec![Command::SetSelection {
                name: "s1".into(),
                selection: Selection::faces([first_face]),
            }],
            &mut exec,
        )
        .unwrap();
        doc.apply_commands(
            "step-2",
            vec![Command::Operation {
                operation: Operation::SetMaterial {
                    faces: vec![first_face],
                    material: 3,
                },
                output_prefix: None,
            }],
            &mut exec,
        )
        .unwrap();
        doc.apply_commands(
            "step-3",
            vec![Command::SetSelection {
                name: "s2".into(),
                selection: Selection::faces(all_faces.iter().copied().take(8)),
            }],
            &mut exec,
        )
        .unwrap();
        doc.apply_commands(
            "step-4",
            vec![Command::SelectNormal {
                name: "top".into(),
                normal: [0.0, 1.0, 0.0],
                min_dot: 0.7,
            }],
            &mut exec,
        )
        .unwrap();
        doc.apply_commands(
            "step-5",
            vec![Command::Operation {
                operation: Operation::SetMaterial {
                    faces: vec![first_face],
                    material: 0,
                },
                output_prefix: None,
            }],
            &mut exec,
        )
        .unwrap();

        let history_len = doc.state.history.len();
        assert_eq!(history_len, 6);
        let naive_mesh_slots = 2 * history_len + 1; // 13 mesh slots across history + current

        let (bin, report) = doc.to_binary().unwrap();
        let compact_json = doc.to_compact_json().unwrap();

        // Only 3 unique meshes exist: empty base, sphere (mat 0), sphere (mat 3).
        assert_eq!(report.unique_meshes, 3);
        assert!(
            report.unique_meshes * 3 < naive_mesh_slots,
            "expected strong deduplication: {} unique vs {} slots",
            report.unique_meshes,
            naive_mesh_slots
        );
        assert!(
            bin.len() * 3 < compact_json.len(),
            "expected binary ({} bytes) to be much smaller than compact JSON ({} bytes)",
            bin.len(),
            compact_json.len()
        );

        let loaded = Document::from_binary(&bin).unwrap();
        assert!(loaded.state == doc.state);
    }

    #[test]
    fn binary_checkpoint_rejects_tamper_bad_magic_bad_version_and_truncation() {
        let mut exec = ReferenceExecutor;
        let mut doc = Document::new(PolyMesh::default()).unwrap();
        doc.apply(
            "req-box",
            vec![Operation::Primitive(Primitive::Box {
                size: [1.0, 1.0, 1.0],
            })],
            &mut exec,
        )
        .unwrap();
        let (valid, _) = doc.to_binary().unwrap();

        // 1) Tampered payload byte -> checksum mismatch
        let mut tampered = valid.clone();
        let mid = valid.len() / 2;
        tampered[mid] ^= 0x01;
        let err = Document::from_binary(&tampered).err().unwrap().to_string();
        assert!(
            err.contains("checksum"),
            "expected checksum error, got: {err}"
        );

        // 2) Tampered checksum byte -> checksum mismatch
        let mut bad_sum = valid.clone();
        *bad_sum.last_mut().unwrap() ^= 0x80;
        let err = Document::from_binary(&bad_sum).err().unwrap().to_string();
        assert!(
            err.contains("checksum"),
            "expected checksum error, got: {err}"
        );

        // 3) Bad magic
        let mut bad_magic = valid.clone();
        bad_magic[0] = b'X';
        let err = Document::from_binary(&bad_magic).err().unwrap().to_string();
        assert!(err.contains("magic"), "expected magic error, got: {err}");

        // 4) Bad version
        let mut bad_ver = valid.clone();
        bad_ver[8..12].copy_from_slice(&2u32.to_le_bytes());
        let err = Document::from_binary(&bad_ver).err().unwrap().to_string();
        assert!(
            err.contains("version"),
            "expected version error, got: {err}"
        );

        // 5) Truncated buffer (both shorter than header and mid-payload)
        assert!(Document::from_binary(&valid[..10]).is_err());
        assert!(Document::from_binary(&valid[..valid.len() - 1]).is_err());
        assert!(Document::from_binary(&[]).is_err());

        // 6) Oversized rejection on load_binary (directory is not a regular file)
        let dir_err = Document::load_binary(std::env::temp_dir()).err().unwrap();
        assert!(dir_err.to_string().contains("regular file"));
    }
}
