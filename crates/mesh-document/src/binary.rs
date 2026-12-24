//! Compact deduplicated binary native checkpoints.
//!
//! Format (`GEOMBIN1`, version 3; versions 1 and 2 remain fully supported on decode):
//! - `magic`: `[u8; 8]` = `b"GEOMBIN1"`
//! - `version`: `u32` LE (`1` = legacy fixed-width pool + raw commands; `2` = varint pool + interned Boolean operands + deduplicated history/request metadata; `3` = adds deduplicated binary texture blob pool + transactional `GameAssetState` referencing mesh & blob pools)
//! - `mesh_count`: `u32` LE
//! - `mesh_pool`: `mesh_count` back-to-back little-endian encoded `PolyMesh` entries
//! - (v3 only) `blob_count`: `u32` LE + `blob_pool` (`len: u32` LE + raw bytes)
//! - `metadata_len`: `u32` LE
//! - `metadata_json`: compact UTF-8 JSON referencing pool indices
//! - `checksum`: `u64` LE FNV-1a64 over all preceding bytes

use super::{
    Checkpoint, Command, CommitReceipt, Content, DimensionTarget, Document, DocumentCollider,
    DocumentError, DocumentLod, EntityRef, Entry, GameAssetState, HistoryEntry, MAX_FILE_BYTES,
    MateConstraint, NEXT_DOCUMENT, Provenance, Request, Result, SceneGraph, SceneNode, Selection,
    components, guards, native, program,
};
use mesh_model::{
    BooleanKind, EdgeId, FaceId, FaceShading, Operation, PolyEdge, PolyFace, PolyMesh,
    QuadDiagonal, VertexId, assembly::Frame, character_skin, game::export::Material,
    moldpack::PackSocket,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    io::Read,
    path::Path,
    sync::{Arc, atomic::Ordering},
};

const MAGIC: &[u8; 8] = b"GEOMBIN1";
const VERSION_V1: u32 = 1;
const VERSION_V2: u32 = 2;
const VERSION: u32 = 3;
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

fn is_empty_map<K, V>(map: &&BTreeMap<K, V>) -> bool {
    map.is_empty()
}

fn is_empty_set<T>(set: &&BTreeSet<T>) -> bool {
    set.is_empty()
}

fn is_false(value: &bool) -> bool {
    !*value
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BinaryProgramState {
    definition: program::Program,
    base_mesh: u32,
}

#[derive(Serialize)]
struct BinaryProgramStateRef<'a> {
    definition: &'a program::Program,
    base_mesh: u32,
}

// --- Version 1 wire metadata (backwards-compatible decode; test-only encode) ---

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

#[cfg(test)]
#[derive(Serialize)]
struct BinaryContentV1Ref<'a> {
    #[serde(skip_serializing_if = "is_empty_map")]
    components: &'a BTreeMap<String, components::ComponentSelection>,
    #[serde(skip_serializing_if = "Option::is_none")]
    program: Option<BinaryProgramStateRef<'a>>,
    mesh: u32,
    selections: &'a BTreeMap<String, Selection>,
    outputs: &'a BTreeMap<String, Selection>,
}

#[cfg(test)]
#[derive(Serialize)]
struct BinaryEntryV1Ref<'a> {
    before: BinaryContentV1Ref<'a>,
    after: BinaryContentV1Ref<'a>,
    commands: &'a [Command],
    receipt: &'a CommitReceipt,
    operation_version: u32,
}

#[cfg(test)]
#[derive(Serialize)]
struct BinaryCheckpointV1Ref<'a> {
    document_id: &'a str,
    schema: u32,
    capabilities: &'a [String],
    revision: u64,
    next_id: u64,
    content: BinaryContentV1Ref<'a>,
    history: Vec<BinaryEntryV1Ref<'a>>,
    cursor: usize,
    requests: &'a BTreeMap<String, Request>,
    #[serde(skip_serializing_if = "is_empty_set")]
    retired_requests: &'a BTreeSet<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    history_base_revision: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    dimension_target: Option<&'a DimensionTarget>,
}

// --- Version 2 & 3 wire metadata (interned Boolean operands + deduplicated history/requests + GameAssetState) ---

#[derive(Serialize)]
struct BinaryLodRef {
    level: usize,
    target_triangles: usize,
    actual_triangles: usize,
    mesh: u32,
    max_distance_error: f32,
    max_normal_error_deg: f32,
    source_revision: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BinaryLod {
    level: usize,
    target_triangles: usize,
    actual_triangles: usize,
    mesh: u32,
    max_distance_error: f32,
    max_normal_error_deg: f32,
    source_revision: u64,
}

#[derive(Serialize)]
struct BinaryColliderRef<'a> {
    name: &'a str,
    kind: &'a str,
    mesh: u32,
    bounds: ([f32; 3], [f32; 3]),
    source_revision: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BinaryCollider {
    name: String,
    kind: String,
    mesh: u32,
    bounds: ([f32; 3], [f32; 3]),
    source_revision: u64,
}

#[derive(Serialize)]
struct BinaryGameAssetStateRef<'a> {
    #[serde(skip_serializing_if = "is_empty_map")]
    materials: &'a BTreeMap<u32, Material>,
    #[serde(skip_serializing_if = "is_empty_map")]
    material_names: &'a BTreeMap<String, u32>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    lods: Vec<BinaryLodRef>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    colliders: Vec<BinaryColliderRef<'a>>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    embedded_textures: BTreeMap<&'a str, u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    high_poly_source: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    character_skin: Option<&'a character_skin::Definition>,
    #[serde(skip_serializing_if = "Option::is_none")]
    character_ragdoll: Option<&'a character_skin::RagdollSpec>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    character_sockets: &'a Vec<PackSocket>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BinaryGameAssetState {
    #[serde(default)]
    materials: BTreeMap<u32, Material>,
    #[serde(default)]
    material_names: BTreeMap<String, u32>,
    #[serde(default)]
    lods: Vec<BinaryLod>,
    #[serde(default)]
    colliders: Vec<BinaryCollider>,
    #[serde(default)]
    embedded_textures: BTreeMap<String, u32>,
    #[serde(default)]
    high_poly_source: Option<u32>,
    #[serde(default)]
    character_skin: Option<character_skin::Definition>,
    #[serde(default)]
    character_ragdoll: Option<character_skin::RagdollSpec>,
    #[serde(default)]
    character_sockets: Vec<PackSocket>,
}

#[derive(Serialize)]
struct BinarySceneNodeRef<'a> {
    name: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    parent: Option<&'a str>,
    mesh: u32,
    local_transform: &'a Frame,
    #[serde(skip_serializing_if = "Option::is_none")]
    game_assets: Option<Box<BinaryGameAssetStateRef<'a>>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    mate: Option<&'a MateConstraint>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BinarySceneNode {
    name: String,
    #[serde(default)]
    parent: Option<String>,
    mesh: u32,
    #[serde(default)]
    local_transform: Frame,
    #[serde(default)]
    game_assets: Option<Box<BinaryGameAssetState>>,
    #[serde(default)]
    mate: Option<MateConstraint>,
}

#[derive(Serialize)]
struct BinarySceneGraphRef<'a> {
    nodes: BTreeMap<&'a str, BinarySceneNodeRef<'a>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BinarySceneGraph {
    #[serde(default)]
    nodes: BTreeMap<String, BinarySceneNode>,
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum BinaryCommandRef<'a> {
    BooleanSolid {
        kind: BooleanKind,
        operand_mesh: u32,
        #[serde(skip_serializing_if = "is_empty_map")]
        operand_roles: &'a BTreeMap<String, Vec<FaceId>>,
        #[serde(skip_serializing_if = "Option::is_none")]
        output_prefix: Option<&'a str>,
    },
    AttributedBooleanSolid {
        kind: BooleanKind,
        operand_mesh: u32,
        #[serde(skip_serializing_if = "is_empty_map")]
        operand_roles: &'a BTreeMap<String, Vec<FaceId>>,
        #[serde(skip_serializing_if = "Option::is_none")]
        output_prefix: Option<&'a str>,
    },
    Boolean {
        kind: BooleanKind,
        operand_mesh: u32,
        #[serde(skip_serializing_if = "Option::is_none")]
        output_prefix: Option<&'a str>,
    },
    SetGameAssets {
        state: Box<BinaryGameAssetStateRef<'a>>,
    },
    SetSceneGraph {
        graph: Box<BinarySceneGraphRef<'a>>,
    },
    Raw(&'a Command),
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
enum BinaryCommand {
    BooleanSolid {
        kind: BooleanKind,
        operand_mesh: u32,
        #[serde(default)]
        operand_roles: BTreeMap<String, Vec<FaceId>>,
        #[serde(default)]
        output_prefix: Option<String>,
    },
    AttributedBooleanSolid {
        kind: BooleanKind,
        operand_mesh: u32,
        #[serde(default)]
        operand_roles: BTreeMap<String, Vec<FaceId>>,
        #[serde(default)]
        output_prefix: Option<String>,
    },
    Boolean {
        kind: BooleanKind,
        operand_mesh: u32,
        #[serde(default)]
        output_prefix: Option<String>,
    },
    SetGameAssets {
        state: Box<BinaryGameAssetState>,
    },
    SetSceneGraph {
        graph: Box<BinarySceneGraph>,
    },
    Raw(Box<Command>),
}

#[derive(Serialize)]
struct BinaryProvenanceRef<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    program_step: Option<&'a str>,
    operation_index: usize,
    operation_version: u32,
    backend: &'a str,
    #[serde(skip_serializing_if = "String::is_empty")]
    created: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    removed: String,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    output_roles: BTreeMap<&'a str, String>,
    #[serde(skip_serializing_if = "is_empty_map")]
    face_ancestry: &'a BTreeMap<FaceId, Vec<FaceId>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BinaryProvenance {
    #[serde(default)]
    program_step: Option<String>,
    operation_index: usize,
    operation_version: u32,
    backend: String,
    #[serde(default)]
    created: String,
    #[serde(default)]
    removed: String,
    #[serde(default)]
    output_roles: BTreeMap<String, String>,
    #[serde(default)]
    face_ancestry: BTreeMap<FaceId, Vec<FaceId>>,
}

#[derive(Serialize)]
struct BinaryReceiptRef<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    goals: Option<&'a guards::GuardReport>,
    request_id: &'a str,
    revision: u64,
    backend: &'a str,
    #[serde(skip_serializing_if = "is_false")]
    replayed: bool,
    #[serde(skip_serializing_if = "is_false")]
    outputs_from_after: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    outputs: Option<BTreeMap<&'a str, String>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    provenance: Vec<BinaryProvenanceRef<'a>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BinaryReceipt {
    #[serde(default)]
    goals: Option<guards::GuardReport>,
    request_id: String,
    revision: u64,
    backend: String,
    #[serde(default)]
    replayed: bool,
    #[serde(default)]
    outputs_from_after: bool,
    #[serde(default)]
    outputs: Option<BTreeMap<String, String>>,
    #[serde(default)]
    provenance: Vec<BinaryProvenance>,
}

#[derive(Serialize)]
struct BinaryContentV2Ref<'a> {
    #[serde(skip_serializing_if = "is_empty_map")]
    components: &'a BTreeMap<String, components::ComponentSelection>,
    #[serde(skip_serializing_if = "Option::is_none")]
    program: Option<BinaryProgramStateRef<'a>>,
    mesh: u32,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    selections: BTreeMap<&'a str, String>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    outputs: BTreeMap<&'a str, String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    game_assets: Option<Box<BinaryGameAssetStateRef<'a>>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    scene_graph: Option<Box<BinarySceneGraphRef<'a>>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BinaryContentV2 {
    #[serde(default)]
    components: BTreeMap<String, components::ComponentSelection>,
    #[serde(default)]
    program: Option<BinaryProgramState>,
    mesh: u32,
    #[serde(default)]
    selections: BTreeMap<String, String>,
    #[serde(default)]
    outputs: BTreeMap<String, String>,
    #[serde(default)]
    game_assets: Option<Box<BinaryGameAssetState>>,
    #[serde(default)]
    scene_graph: Option<Box<BinarySceneGraph>>,
}

#[derive(Serialize)]
struct BinaryEntryV2Ref<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    before: Option<BinaryContentV2Ref<'a>>,
    after: BinaryContentV2Ref<'a>,
    commands: Vec<BinaryCommandRef<'a>>,
    receipt: BinaryReceiptRef<'a>,
    operation_version: u32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BinaryEntryV2 {
    #[serde(default)]
    before: Option<BinaryContentV2>,
    after: BinaryContentV2,
    commands: Vec<BinaryCommand>,
    receipt: BinaryReceipt,
    operation_version: u32,
}

#[derive(Serialize)]
struct BinaryRequestRef<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    commands_from_history: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    commands: Option<Vec<BinaryCommandRef<'a>>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    receipt_from_history: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    receipt: Option<BinaryReceiptRef<'a>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BinaryRequest {
    #[serde(default)]
    commands_from_history: Option<u32>,
    #[serde(default)]
    commands: Option<Vec<BinaryCommand>>,
    #[serde(default)]
    receipt_from_history: Option<u32>,
    #[serde(default)]
    receipt: Option<BinaryReceipt>,
}

#[derive(Serialize)]
struct BinaryCheckpointV2Ref<'a> {
    document_id: &'a str,
    schema: u32,
    capabilities: &'a [String],
    revision: u64,
    next_id: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    content: Option<BinaryContentV2Ref<'a>>,
    history: Vec<BinaryEntryV2Ref<'a>>,
    cursor: usize,
    requests: BTreeMap<&'a str, BinaryRequestRef<'a>>,
    #[serde(skip_serializing_if = "is_empty_set")]
    retired_requests: &'a BTreeSet<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    history_base_revision: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    dimension_target: Option<&'a DimensionTarget>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BinaryCheckpointV2 {
    document_id: String,
    schema: u32,
    capabilities: Vec<String>,
    revision: u64,
    next_id: u64,
    #[serde(default)]
    content: Option<BinaryContentV2>,
    history: Vec<BinaryEntryV2>,
    cursor: usize,
    requests: BTreeMap<String, BinaryRequest>,
    #[serde(default)]
    retired_requests: BTreeSet<String>,
    #[serde(default)]
    history_base_revision: Option<u64>,
    #[serde(default)]
    dimension_target: Option<DimensionTarget>,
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

fn push_varint_u64(out: &mut Vec<u8>, mut v: u64) {
    while v >= 0x80 {
        out.push((v as u8) | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}

#[cfg(test)]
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

fn encode_mesh_v2(mesh: &PolyMesh, out: &mut Vec<u8>) -> Result<()> {
    let estimated = 16usize
        .saturating_add(mesh.vertices.len().saturating_mul(14))
        .saturating_add(mesh.edges.len().saturating_mul(6))
        .saturating_add(mesh.faces.len().saturating_mul(44));
    out.reserve(estimated);
    push_varint_u64(out, mesh.next_id);

    // Vertices: ascending delta-encoded VertexId + 3 exact f32 bit patterns
    push_varint_u64(
        out,
        u64::from(to_u32_len(mesh.vertices.len(), "vertex count")?),
    );
    let mut prev_vertex_id: Option<u64> = None;
    for (&id, pos) in &mesh.vertices {
        let delta = match prev_vertex_id {
            None => id.0,
            Some(prev) => id.0 - prev - 1,
        };
        prev_vertex_id = Some(id.0);
        push_varint_u64(out, delta);
        for coord in pos {
            push_u32(out, coord.to_bits());
        }
    }

    // Faces: ascending delta-encoded FaceId + compact flags + varint vertex IDs + exact UVs
    push_varint_u64(out, u64::from(to_u32_len(mesh.faces.len(), "face count")?));
    let mut prev_face_id: Option<u64> = None;
    for (&id, face) in &mesh.faces {
        let delta = match prev_face_id {
            None => id.0,
            Some(prev) => id.0 - prev - 1,
        };
        prev_face_id = Some(id.0);
        push_varint_u64(out, delta);

        let mut flags = 0u8;
        if matches!(face.shading, FaceShading::Smooth) {
            flags |= 0x01;
        }
        match face.quad_diagonal {
            None => {}
            Some(QuadDiagonal::ZeroTwo) => flags |= 1 << 1,
            Some(QuadDiagonal::OneThree) => flags |= 2 << 1,
        }
        if face.material != 0 {
            flags |= 0x08;
        }
        let has_uvs = !face.corner_uvs.is_empty();
        let uvs_match_verts = has_uvs && face.corner_uvs.len() == face.vertices.len();
        if uvs_match_verts {
            flags |= 0x10;
        } else if has_uvs {
            flags |= 0x20;
        }
        let has_holes = !face.hole_starts.is_empty() || !face.hole_names.is_empty();
        if has_holes {
            flags |= 0x40;
        }
        out.push(flags);

        if face.material != 0 {
            push_varint_u64(out, u64::from(face.material));
        }

        push_varint_u64(
            out,
            u64::from(to_u32_len(face.vertices.len(), "face vertex count")?),
        );
        for &vid in &face.vertices {
            push_varint_u64(out, vid.0);
        }

        if has_uvs {
            if !uvs_match_verts {
                push_varint_u64(
                    out,
                    u64::from(to_u32_len(face.corner_uvs.len(), "face corner_uv count")?),
                );
            }
            for uv in &face.corner_uvs {
                push_u32(out, uv[0].to_bits());
                push_u32(out, uv[1].to_bits());
            }
        }

        if has_holes {
            push_varint_u64(
                out,
                u64::from(to_u32_len(
                    face.hole_starts.len(),
                    "face hole_starts count",
                )?),
            );
            for &start in &face.hole_starts {
                push_varint_u64(out, u64::from(start));
            }
            push_varint_u64(
                out,
                u64::from(to_u32_len(face.hole_names.len(), "face hole_names count")?),
            );
            for name in &face.hole_names {
                let bytes = name.as_bytes();
                push_varint_u64(out, u64::from(to_u32_len(bytes.len(), "hole name length")?));
                out.extend_from_slice(bytes);
            }
        }
    }

    // Edges: ascending delta-encoded EdgeId + varint endpoints + compact seam/crease flags
    push_varint_u64(out, u64::from(to_u32_len(mesh.edges.len(), "edge count")?));
    let mut prev_edge_id: Option<u64> = None;
    for (&id, edge) in &mesh.edges {
        let delta = match prev_edge_id {
            None => id.0,
            Some(prev) => id.0 - prev - 1,
        };
        prev_edge_id = Some(id.0);
        push_varint_u64(out, delta);
        push_varint_u64(out, edge.vertices[0].0);
        push_varint_u64(out, edge.vertices[1].0);
        let crease_bits = edge.crease.to_bits();
        let mut flags = u8::from(edge.seam);
        if crease_bits != 0 {
            flags |= 0x02;
        }
        out.push(flags);
        if crease_bits != 0 {
            push_u32(out, crease_bits);
        }
    }

    // Game attributes: uv1 & colors
    push_varint_u64(
        out,
        u64::from(to_u32_len(
            mesh.game_attributes.uv1.len(),
            "uv1 face count",
        )?),
    );
    let mut prev_uv1_id: Option<u64> = None;
    for (&face_id, uvs) in &mesh.game_attributes.uv1 {
        let delta = match prev_uv1_id {
            None => face_id.0,
            Some(prev) => face_id.0 - prev - 1,
        };
        prev_uv1_id = Some(face_id.0);
        push_varint_u64(out, delta);
        push_varint_u64(out, u64::from(to_u32_len(uvs.len(), "uv1 corner count")?));
        for uv in uvs {
            push_u32(out, uv[0].to_bits());
            push_u32(out, uv[1].to_bits());
        }
    }

    push_varint_u64(
        out,
        u64::from(to_u32_len(
            mesh.game_attributes.colors.len(),
            "color face count",
        )?),
    );
    let mut prev_color_id: Option<u64> = None;
    for (&face_id, colors) in &mesh.game_attributes.colors {
        let delta = match prev_color_id {
            None => face_id.0,
            Some(prev) => face_id.0 - prev - 1,
        };
        prev_color_id = Some(face_id.0);
        push_varint_u64(out, delta);
        push_varint_u64(
            out,
            u64::from(to_u32_len(colors.len(), "color corner count")?),
        );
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

fn content_bit_eq(a: &Content, b: &Content) -> bool {
    if std::ptr::eq(a, b) {
        return true;
    }
    mesh_bit_eq(&a.mesh, &b.mesh)
        && a.selections == b.selections
        && a.outputs == b.outputs
        && a.components == b.components
        && a.game_assets.bit_eq(&b.game_assets)
        && a.scene_graph.bit_eq(&b.scene_graph, mesh_bit_eq)
        && match (&a.program, &b.program) {
            (None, None) => true,
            (Some(pa), Some(pb)) => {
                pa.definition == pb.definition && mesh_bit_eq(&pa.base, &pb.base)
            }
            _ => false,
        }
}

struct BlobPool<'a> {
    data: Vec<u8>,
    blobs: Vec<&'a [u8]>,
    buckets: BTreeMap<u64, Vec<u32>>,
}

impl<'a> BlobPool<'a> {
    fn new() -> Self {
        Self {
            data: Vec::new(),
            blobs: Vec::new(),
            buckets: BTreeMap::new(),
        }
    }

    fn intern(&mut self, bytes: &'a [u8]) -> Result<u32> {
        let hash = fnv1a64_bytes(bytes);
        if let Some(indices) = self.buckets.get(&hash) {
            for &idx in indices {
                if self.blobs[idx as usize] == bytes {
                    return Ok(idx);
                }
            }
        }
        let idx = to_u32_len(self.blobs.len(), "blob pool count")?;
        let len = to_u32_len(bytes.len(), "blob length")?;
        push_u32(&mut self.data, len);
        self.data.extend_from_slice(bytes);
        self.blobs.push(bytes);
        self.buckets.entry(hash).or_default().push(idx);
        Ok(idx)
    }

    fn len(&self) -> usize {
        self.blobs.len()
    }
}

struct MeshPool<'a> {
    data: Vec<u8>,
    ranges: Vec<(usize, usize)>,
    meshes: Vec<&'a PolyMesh>,
    last_idx: Option<u32>,
    // Lookup-only deduplication indices; interned mesh IDs are assigned in deterministic call order.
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
        self.intern_with(mesh, encode_mesh_v2)
    }

    fn intern_with(
        &mut self,
        mesh: &'a PolyMesh,
        encode: fn(&PolyMesh, &mut Vec<u8>) -> Result<()>,
    ) -> Result<u32> {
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
        encode(mesh, &mut self.data)?;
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

    fn read_u8(&mut self) -> Result<u8> {
        Ok(self.read_bytes(1)?[0])
    }

    fn read_u32(&mut self) -> Result<u32> {
        Ok(u32_le(self.read_bytes(4)?))
    }

    fn read_u64(&mut self) -> Result<u64> {
        Ok(u64_le(self.read_bytes(8)?))
    }

    fn read_varint_u64(&mut self) -> Result<u64> {
        let mut value = 0u64;
        let mut shift = 0u32;
        loop {
            let byte = self.read_u8()?;
            if shift == 63 && byte > 1 {
                return Err(DocumentError::Invalid(
                    "varint overflow in binary checkpoint".into(),
                ));
            }
            value |= u64::from(byte & 0x7f) << shift;
            if (byte & 0x80) == 0 {
                return Ok(value);
            }
            shift += 7;
        }
    }

    fn read_varint_u32(&mut self) -> Result<u32> {
        u32::try_from(self.read_varint_u64()?)
            .map_err(|_| DocumentError::Invalid("binary checkpoint u32 value out of range".into()))
    }

    fn read_varint_usize(&mut self) -> Result<usize> {
        Ok(self.read_varint_u32()? as usize)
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

fn next_delta_id(prev: &mut Option<u64>, delta: u64, label: &str) -> Result<u64> {
    let id = match *prev {
        None => delta,
        Some(p) => p
            .checked_add(1)
            .and_then(|v| v.checked_add(delta))
            .ok_or_else(|| {
                DocumentError::Invalid(format!("{label} ID overflow in binary checkpoint"))
            })?,
    };
    *prev = Some(id);
    Ok(id)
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

fn decode_mesh_v2(r: &mut Reader<'_>) -> Result<PolyMesh> {
    let next_id = r.read_varint_u64()?;

    // Vertices: at least 1 byte delta + 12 bytes coordinates
    let vertex_count = r.read_varint_usize()?;
    r.check_count(vertex_count, 13)?;
    let mut vertices = BTreeMap::new();
    let mut prev_vertex_id = None;
    for _ in 0..vertex_count {
        let id_val = next_delta_id(&mut prev_vertex_id, r.read_varint_u64()?, "vertex")?;
        let p = r.read_bytes(12)?;
        let pos = [f32_le(&p[0..4]), f32_le(&p[4..8]), f32_le(&p[8..12])];
        vertices.insert(VertexId(id_val), pos);
    }

    // Faces: at least 1 byte delta + 1 byte flags + 1 byte v_count
    let face_count = r.read_varint_usize()?;
    r.check_count(face_count, 3)?;
    let mut faces = BTreeMap::new();
    let mut prev_face_id = None;
    for _ in 0..face_count {
        let id_val = next_delta_id(&mut prev_face_id, r.read_varint_u64()?, "face")?;
        let flags = r.read_u8()?;
        if (flags & 0x80) != 0 || (flags & 0x30) == 0x30 {
            return Err(DocumentError::Invalid(
                "invalid face flags in binary checkpoint".into(),
            ));
        }
        let shading = if (flags & 0x01) != 0 {
            FaceShading::Smooth
        } else {
            FaceShading::Flat
        };
        let quad_diagonal = match (flags >> 1) & 0x03 {
            0 => None,
            1 => Some(QuadDiagonal::ZeroTwo),
            2 => Some(QuadDiagonal::OneThree),
            _ => {
                return Err(DocumentError::Invalid(
                    "invalid quad diagonal discriminant in binary checkpoint".into(),
                ));
            }
        };
        let material = if (flags & 0x08) != 0 {
            r.read_varint_u32()?
        } else {
            0
        };

        let v_count = r.read_varint_usize()?;
        r.check_count(v_count, 1)?;
        let mut face_vertices = Vec::with_capacity(v_count);
        for _ in 0..v_count {
            face_vertices.push(VertexId(r.read_varint_u64()?));
        }

        let uv_count = if (flags & 0x10) != 0 {
            v_count
        } else if (flags & 0x20) != 0 {
            r.read_varint_usize()?
        } else {
            0
        };
        let mut corner_uvs = Vec::with_capacity(uv_count);
        if uv_count > 0 {
            let uv_bytes = r.read_checked_slice(uv_count, 8)?;
            for chunk in uv_bytes.as_chunks::<8>().0 {
                corner_uvs.push([f32_le(&chunk[0..4]), f32_le(&chunk[4..8])]);
            }
        }

        let (hole_starts, hole_names) = if (flags & 0x40) != 0 {
            let hole_start_count = r.read_varint_usize()?;
            r.check_count(hole_start_count, 1)?;
            let mut starts = Vec::with_capacity(hole_start_count);
            for _ in 0..hole_start_count {
                starts.push(r.read_varint_u32()?);
            }
            let hole_name_count = r.read_varint_usize()?;
            r.check_count(hole_name_count, 1)?;
            let mut names = Vec::with_capacity(hole_name_count);
            for _ in 0..hole_name_count {
                let len = r.read_varint_usize()?;
                let raw = r.read_bytes(len)?;
                let name = std::str::from_utf8(raw).map_err(|_| {
                    DocumentError::Invalid("invalid UTF-8 hole name in binary checkpoint".into())
                })?;
                names.push(name.to_owned());
            }
            (starts, names)
        } else {
            (Vec::new(), Vec::new())
        };

        faces.insert(
            FaceId(id_val),
            PolyFace {
                quad_diagonal,
                shading,
                vertices: face_vertices,
                corner_uvs,
                material,
                hole_starts,
                hole_names,
            },
        );
    }

    // Edges: at least 1 byte delta + 1 byte v0 + 1 byte v1 + 1 byte flags
    let edge_count = r.read_varint_usize()?;
    r.check_count(edge_count, 4)?;
    let mut edges = BTreeMap::new();
    let mut prev_edge_id = None;
    for _ in 0..edge_count {
        let id_val = next_delta_id(&mut prev_edge_id, r.read_varint_u64()?, "edge")?;
        let v0 = VertexId(r.read_varint_u64()?);
        let v1 = VertexId(r.read_varint_u64()?);
        let flags = r.read_u8()?;
        if (flags & !0x03) != 0 {
            return Err(DocumentError::Invalid(
                "invalid edge flags in binary checkpoint".into(),
            ));
        }
        let seam = (flags & 0x01) != 0;
        let crease = if (flags & 0x02) != 0 {
            f32::from_bits(r.read_u32()?)
        } else {
            0.0
        };
        edges.insert(
            EdgeId(id_val),
            PolyEdge {
                vertices: [v0, v1],
                seam,
                crease,
            },
        );
    }

    // Game attributes: uv1 (at least 2 bytes per face entry)
    let uv1_face_count = r.read_varint_usize()?;
    r.check_count(uv1_face_count, 2)?;
    let mut uv1 = BTreeMap::new();
    let mut prev_uv1_id = None;
    for _ in 0..uv1_face_count {
        let face_id = FaceId(next_delta_id(
            &mut prev_uv1_id,
            r.read_varint_u64()?,
            "uv1 face",
        )?);
        let corner_count = r.read_varint_usize()?;
        let corner_bytes = r.read_checked_slice(corner_count, 8)?;
        let mut corners = Vec::with_capacity(corner_count);
        for chunk in corner_bytes.as_chunks::<8>().0 {
            corners.push([f32_le(&chunk[0..4]), f32_le(&chunk[4..8])]);
        }
        uv1.insert(face_id, corners);
    }

    // Game attributes: colors (at least 2 bytes per face entry)
    let color_face_count = r.read_varint_usize()?;
    r.check_count(color_face_count, 2)?;
    let mut colors = BTreeMap::new();
    let mut prev_color_id = None;
    for _ in 0..color_face_count {
        let face_id = FaceId(next_delta_id(
            &mut prev_color_id,
            r.read_varint_u64()?,
            "color face",
        )?);
        let corner_count = r.read_varint_usize()?;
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
        colors.insert(face_id, corners);
    }

    Ok(PolyMesh {
        game_attributes: mesh_model::game::Attributes { colors, uv1 },
        vertices,
        faces,
        edges,
        next_id,
    })
}

fn encode_entity_refs(entities: &[EntityRef]) -> String {
    use std::fmt::Write as _;
    let mut out = String::with_capacity(entities.len().saturating_mul(6));
    for (idx, entity) in entities.iter().enumerate() {
        if idx > 0 {
            out.push(',');
        }
        let (tag, id) = match *entity {
            EntityRef::Vertex(id) => ('v', id.0),
            EntityRef::Edge(id) => ('e', id.0),
            EntityRef::Face(id) => ('f', id.0),
        };
        let _ = write!(out, "{tag}{id}");
    }
    out
}

fn decode_entity_refs(encoded: &str) -> Result<Vec<EntityRef>> {
    if encoded.is_empty() {
        return Ok(Vec::new());
    }
    let mut entities = Vec::new();
    for token in encoded.split(',') {
        let mut chars = token.chars();
        let tag = chars.next().ok_or_else(|| {
            DocumentError::Invalid("invalid compact entity reference in binary checkpoint".into())
        })?;
        let id_str = chars.as_str();
        if id_str.is_empty() || !id_str.bytes().all(|b| b.is_ascii_digit()) {
            return Err(DocumentError::Invalid(
                "invalid compact entity ID in binary checkpoint".into(),
            ));
        }
        let id: u64 = id_str.parse().map_err(|_| {
            DocumentError::Invalid("invalid compact entity ID in binary checkpoint".into())
        })?;
        let entity = match tag {
            'v' => EntityRef::Vertex(VertexId(id)),
            'e' => EntityRef::Edge(EdgeId(id)),
            'f' => EntityRef::Face(FaceId(id)),
            _ => {
                return Err(DocumentError::Invalid(
                    "invalid compact entity kind in binary checkpoint".into(),
                ));
            }
        };
        entities.push(entity);
    }
    Ok(entities)
}

fn pack_selections(map: &BTreeMap<String, Selection>) -> BTreeMap<&str, String> {
    map.iter()
        .map(|(name, sel)| (name.as_str(), encode_entity_refs(&sel.entities)))
        .collect()
}

fn unpack_selections(map: BTreeMap<String, String>) -> Result<BTreeMap<String, Selection>> {
    let mut out = BTreeMap::new();
    for (name, encoded) in map {
        out.insert(
            name,
            Selection {
                entities: decode_entity_refs(&encoded)?,
            },
        );
    }
    Ok(out)
}

fn pack_provenance_ref(p: &Provenance) -> BinaryProvenanceRef<'_> {
    BinaryProvenanceRef {
        program_step: p.program_step.as_deref(),
        operation_index: p.operation_index,
        operation_version: p.operation_version,
        backend: &p.backend,
        created: encode_entity_refs(&p.created),
        removed: encode_entity_refs(&p.removed),
        output_roles: pack_selections(&p.output_roles),
        face_ancestry: &p.face_ancestry,
    }
}

fn unpack_provenance(p: BinaryProvenance) -> Result<Provenance> {
    Ok(Provenance {
        program_step: p.program_step,
        operation_index: p.operation_index,
        operation_version: p.operation_version,
        backend: p.backend,
        created: decode_entity_refs(&p.created)?,
        removed: decode_entity_refs(&p.removed)?,
        output_roles: unpack_selections(p.output_roles)?,
        face_ancestry: p.face_ancestry,
    })
}

fn pack_receipt_ref<'a>(
    receipt: &'a CommitReceipt,
    after_outputs: Option<&BTreeMap<String, Selection>>,
) -> BinaryReceiptRef<'a> {
    let outputs_from_after = after_outputs.is_some_and(|out| out == &receipt.outputs);
    BinaryReceiptRef {
        goals: receipt.goals.as_ref(),
        request_id: &receipt.request_id,
        revision: receipt.revision,
        backend: &receipt.backend,
        replayed: receipt.replayed,
        outputs_from_after,
        outputs: if outputs_from_after {
            None
        } else {
            Some(pack_selections(&receipt.outputs))
        },
        provenance: receipt.provenance.iter().map(pack_provenance_ref).collect(),
    }
}

fn unpack_receipt(
    receipt: BinaryReceipt,
    after_outputs: Option<&BTreeMap<String, Selection>>,
) -> Result<CommitReceipt> {
    let outputs = match (receipt.outputs_from_after, receipt.outputs, after_outputs) {
        (true, None, Some(after)) => after.clone(),
        (false, Some(encoded), _) => unpack_selections(encoded)?,
        _ => {
            return Err(DocumentError::Invalid(
                "binary checkpoint receipt outputs encoding is inconsistent".into(),
            ));
        }
    };
    let mut provenance = Vec::with_capacity(receipt.provenance.len());
    for p in receipt.provenance {
        provenance.push(unpack_provenance(p)?);
    }
    Ok(CommitReceipt {
        goals: receipt.goals,
        request_id: receipt.request_id,
        revision: receipt.revision,
        backend: receipt.backend,
        replayed: receipt.replayed,
        outputs,
        provenance,
    })
}

fn pack_game_assets_ref<'a>(
    state: &'a GameAssetState,
    pool: &mut MeshPool<'a>,
    blobs: &mut BlobPool<'a>,
) -> Result<BinaryGameAssetStateRef<'a>> {
    let mut lods = Vec::with_capacity(state.lods.len());
    for lod in &state.lods {
        lods.push(BinaryLodRef {
            level: lod.level,
            target_triangles: lod.target_triangles,
            actual_triangles: lod.actual_triangles,
            mesh: pool.intern(&lod.mesh)?,
            max_distance_error: lod.max_distance_error,
            max_normal_error_deg: lod.max_normal_error_deg,
            source_revision: lod.source_revision,
        });
    }
    let mut colliders = Vec::with_capacity(state.colliders.len());
    for col in &state.colliders {
        colliders.push(BinaryColliderRef {
            name: col.name.as_str(),
            kind: col.kind.as_str(),
            mesh: pool.intern(&col.mesh)?,
            bounds: col.bounds,
            source_revision: col.source_revision,
        });
    }
    let mut embedded_textures = BTreeMap::new();
    for (uri, raw) in &state.embedded_textures {
        embedded_textures.insert(uri.as_str(), blobs.intern(raw)?);
    }
    let high_poly_source = match &state.high_poly_source {
        Some(mesh) => Some(pool.intern(mesh)?),
        None => None,
    };
    Ok(BinaryGameAssetStateRef {
        materials: &state.materials,
        material_names: &state.material_names,
        lods,
        colliders,
        embedded_textures,
        high_poly_source,
        character_skin: state.character_skin.as_ref(),
        character_ragdoll: state.character_ragdoll.as_ref(),
        character_sockets: &state.character_sockets,
    })
}

fn lookup_pool_blob(blobs: &[Vec<u8>], idx: u32) -> Result<Vec<u8>> {
    blobs.get(idx as usize).cloned().ok_or_else(|| {
        DocumentError::Invalid("binary checkpoint blob pool index out of range".into())
    })
}

fn unpack_game_assets(
    state: BinaryGameAssetState,
    pool: &[PolyMesh],
    blobs: &[Vec<u8>],
) -> Result<GameAssetState> {
    let mut lods = Vec::with_capacity(state.lods.len());
    for lod in state.lods {
        lods.push(DocumentLod {
            level: lod.level,
            target_triangles: lod.target_triangles,
            actual_triangles: lod.actual_triangles,
            mesh: lookup_pool_mesh(pool, lod.mesh)?,
            max_distance_error: lod.max_distance_error,
            max_normal_error_deg: lod.max_normal_error_deg,
            source_revision: lod.source_revision,
        });
    }
    let mut colliders = Vec::with_capacity(state.colliders.len());
    for col in state.colliders {
        colliders.push(DocumentCollider {
            name: col.name,
            kind: col.kind,
            mesh: lookup_pool_mesh(pool, col.mesh)?,
            bounds: col.bounds,
            source_revision: col.source_revision,
        });
    }
    let mut embedded_textures = BTreeMap::new();
    for (uri, idx) in state.embedded_textures {
        embedded_textures.insert(uri, lookup_pool_blob(blobs, idx)?);
    }
    let high_poly_source = match state.high_poly_source {
        Some(idx) => Some(lookup_pool_mesh(pool, idx)?),
        None => None,
    };
    Ok(GameAssetState {
        materials: state.materials,
        material_names: state.material_names,
        lods,
        colliders,
        embedded_textures,
        high_poly_source,
        character_skin: state.character_skin,
        character_ragdoll: state.character_ragdoll,
        character_sockets: state.character_sockets,
    })
}

fn pack_command_ref<'a>(
    command: &'a Command,
    pool: &mut MeshPool<'a>,
    blobs: &mut BlobPool<'a>,
) -> Result<BinaryCommandRef<'a>> {
    match command {
        Command::Operation {
            operation:
                Operation::BooleanSolid {
                    kind,
                    operand,
                    operand_roles,
                },
            output_prefix,
        } => Ok(BinaryCommandRef::BooleanSolid {
            kind: *kind,
            operand_mesh: pool.intern(operand)?,
            operand_roles,
            output_prefix: output_prefix.as_deref(),
        }),
        Command::Operation {
            operation:
                Operation::AttributedBooleanSolid {
                    kind,
                    operand,
                    operand_roles,
                },
            output_prefix,
        } => Ok(BinaryCommandRef::AttributedBooleanSolid {
            kind: *kind,
            operand_mesh: pool.intern(operand)?,
            operand_roles,
            output_prefix: output_prefix.as_deref(),
        }),
        Command::Operation {
            operation: Operation::Boolean { kind, operand },
            output_prefix,
        } => Ok(BinaryCommandRef::Boolean {
            kind: *kind,
            operand_mesh: pool.intern(operand)?,
            output_prefix: output_prefix.as_deref(),
        }),
        Command::SetGameAssets { state } => Ok(BinaryCommandRef::SetGameAssets {
            state: Box::new(pack_game_assets_ref(state, pool, blobs)?),
        }),
        Command::SetSceneGraph { graph } => Ok(BinaryCommandRef::SetSceneGraph {
            graph: Box::new(pack_scene_graph_ref(graph, pool, blobs)?),
        }),
        other => Ok(BinaryCommandRef::Raw(other)),
    }
}

fn pack_commands_ref<'a>(
    commands: &'a [Command],
    pool: &mut MeshPool<'a>,
    blobs: &mut BlobPool<'a>,
) -> Result<Vec<BinaryCommandRef<'a>>> {
    let mut packed = Vec::with_capacity(commands.len());
    for cmd in commands {
        packed.push(pack_command_ref(cmd, pool, blobs)?);
    }
    Ok(packed)
}

fn lookup_pool_mesh(pool: &[PolyMesh], idx: u32) -> Result<PolyMesh> {
    pool.get(idx as usize).cloned().ok_or_else(|| {
        DocumentError::Invalid("binary checkpoint mesh pool index out of range".into())
    })
}

fn lookup_content_mesh(
    pool: &[PolyMesh],
    idx: u32,
    content_pool_refs: &mut [bool],
) -> Result<PolyMesh> {
    let slot = idx as usize;
    let mesh = pool.get(slot).cloned().ok_or_else(|| {
        DocumentError::Invalid("binary checkpoint mesh pool index out of range".into())
    })?;
    content_pool_refs[slot] = true;
    Ok(mesh)
}

fn unpack_command(command: BinaryCommand, pool: &[PolyMesh], blobs: &[Vec<u8>]) -> Result<Command> {
    match command {
        BinaryCommand::BooleanSolid {
            kind,
            operand_mesh,
            operand_roles,
            output_prefix,
        } => Ok(Command::Operation {
            operation: Operation::BooleanSolid {
                kind,
                operand: Box::new(lookup_pool_mesh(pool, operand_mesh)?),
                operand_roles,
            },
            output_prefix,
        }),
        BinaryCommand::AttributedBooleanSolid {
            kind,
            operand_mesh,
            operand_roles,
            output_prefix,
        } => Ok(Command::Operation {
            operation: Operation::AttributedBooleanSolid {
                kind,
                operand: Box::new(lookup_pool_mesh(pool, operand_mesh)?),
                operand_roles,
            },
            output_prefix,
        }),
        BinaryCommand::Boolean {
            kind,
            operand_mesh,
            output_prefix,
        } => Ok(Command::Operation {
            operation: Operation::Boolean {
                kind,
                operand: Box::new(lookup_pool_mesh(pool, operand_mesh)?),
            },
            output_prefix,
        }),
        BinaryCommand::SetGameAssets { state } => Ok(Command::SetGameAssets {
            state: Box::new(unpack_game_assets(*state, pool, blobs)?),
        }),
        BinaryCommand::SetSceneGraph { graph } => Ok(Command::SetSceneGraph {
            graph: Box::new(unpack_scene_graph(*graph, pool, blobs, None)?),
        }),
        BinaryCommand::Raw(command) => Ok(*command),
    }
}

fn unpack_commands(
    commands: Vec<BinaryCommand>,
    pool: &[PolyMesh],
    blobs: &[Vec<u8>],
) -> Result<Vec<Command>> {
    let mut unpacked = Vec::with_capacity(commands.len());
    for cmd in commands {
        unpacked.push(unpack_command(cmd, pool, blobs)?);
    }
    Ok(unpacked)
}

#[cfg(test)]
fn pack_content_v1_ref<'a>(
    content: &'a Content,
    pool: &mut MeshPool<'a>,
) -> Result<BinaryContentV1Ref<'a>> {
    let mesh = pool.intern_with(&content.mesh, encode_mesh)?;
    let program = match &content.program {
        Some(p) => Some(BinaryProgramStateRef {
            definition: &p.definition,
            base_mesh: pool.intern_with(&p.base, encode_mesh)?,
        }),
        None => None,
    };
    Ok(BinaryContentV1Ref {
        components: &content.components,
        program,
        mesh,
        selections: &content.selections,
        outputs: &content.outputs,
    })
}

fn pack_scene_graph_ref<'a>(
    graph: &'a SceneGraph,
    pool: &mut MeshPool<'a>,
    blobs: &mut BlobPool<'a>,
) -> Result<BinarySceneGraphRef<'a>> {
    let mut nodes = BTreeMap::new();
    for (name, node) in &graph.nodes {
        let mesh = pool.intern(&node.mesh)?;
        let game_assets = if node.game_assets.is_empty() {
            None
        } else {
            Some(Box::new(pack_game_assets_ref(
                &node.game_assets,
                pool,
                blobs,
            )?))
        };
        nodes.insert(
            name.as_str(),
            BinarySceneNodeRef {
                name: &node.name,
                parent: node.parent.as_deref(),
                mesh,
                local_transform: &node.local_transform,
                game_assets,
                mate: node.mate.as_ref(),
            },
        );
    }
    Ok(BinarySceneGraphRef { nodes })
}

fn unpack_scene_graph(
    graph: BinarySceneGraph,
    pool: &[PolyMesh],
    blobs: &[Vec<u8>],
    mut content_pool_refs: Option<&mut [bool]>,
) -> Result<SceneGraph> {
    let mut nodes = BTreeMap::new();
    for (name, node) in graph.nodes {
        let mesh = match content_pool_refs.as_deref_mut() {
            Some(refs) => lookup_content_mesh(pool, node.mesh, refs)?,
            None => lookup_pool_mesh(pool, node.mesh)?,
        };
        let game_assets = match node.game_assets {
            Some(ga) => unpack_game_assets(*ga, pool, blobs)?,
            None => GameAssetState::default(),
        };
        nodes.insert(
            name,
            SceneNode {
                name: node.name,
                parent: node.parent,
                mesh,
                local_transform: node.local_transform,
                game_assets,
                mate: node.mate,
            },
        );
    }
    Ok(SceneGraph { nodes })
}

fn unpack_content(
    content: BinaryContent,
    pool: &[PolyMesh],
    content_pool_refs: &mut [bool],
) -> Result<Content> {
    let mesh = lookup_content_mesh(pool, content.mesh, content_pool_refs)?;
    let program = match content.program {
        Some(p) => Some(program::ProgramState {
            definition: p.definition,
            base: lookup_content_mesh(pool, p.base_mesh, content_pool_refs)?,
        }),
        None => None,
    };
    Ok(Content {
        components: content.components,
        program,
        mesh,
        selections: content.selections,
        outputs: content.outputs,
        game_assets: GameAssetState::default(),
        scene_graph: SceneGraph::default(),
    })
}

fn pack_content_v2_ref<'a>(
    content: &'a Content,
    pool: &mut MeshPool<'a>,
    blobs: &mut BlobPool<'a>,
) -> Result<BinaryContentV2Ref<'a>> {
    let mesh = pool.intern(&content.mesh)?;
    let program = match &content.program {
        Some(p) => Some(BinaryProgramStateRef {
            definition: &p.definition,
            base_mesh: pool.intern(&p.base)?,
        }),
        None => None,
    };
    let game_assets = if content.game_assets.is_empty() {
        None
    } else {
        Some(Box::new(pack_game_assets_ref(
            &content.game_assets,
            pool,
            blobs,
        )?))
    };
    let scene_graph = if content.scene_graph.is_empty() {
        None
    } else {
        Some(Box::new(pack_scene_graph_ref(
            &content.scene_graph,
            pool,
            blobs,
        )?))
    };
    Ok(BinaryContentV2Ref {
        components: &content.components,
        program,
        mesh,
        selections: pack_selections(&content.selections),
        outputs: pack_selections(&content.outputs),
        game_assets,
        scene_graph,
    })
}

fn unpack_content_v2(
    content: BinaryContentV2,
    pool: &[PolyMesh],
    blobs: &[Vec<u8>],
    content_pool_refs: &mut [bool],
) -> Result<Content> {
    let mesh = lookup_content_mesh(pool, content.mesh, content_pool_refs)?;
    let program = match content.program {
        Some(p) => Some(program::ProgramState {
            definition: p.definition,
            base: lookup_content_mesh(pool, p.base_mesh, content_pool_refs)?,
        }),
        None => None,
    };
    let game_assets = match content.game_assets {
        Some(ga) => unpack_game_assets(*ga, pool, blobs)?,
        None => GameAssetState::default(),
    };
    let scene_graph = match content.scene_graph {
        Some(sg) => unpack_scene_graph(*sg, pool, blobs, Some(content_pool_refs))?,
        None => SceneGraph::default(),
    };
    Ok(Content {
        components: content.components,
        program,
        mesh,
        selections: unpack_selections(content.selections)?,
        outputs: unpack_selections(content.outputs)?,
        game_assets,
        scene_graph,
    })
}

fn decode_v1_checkpoint(
    metadata_bytes: &[u8],
    pool: &[PolyMesh],
    content_pool_refs: &mut [bool],
) -> Result<Checkpoint> {
    let meta: BinaryCheckpoint = serde_json::from_slice(metadata_bytes)?;
    let content = unpack_content(meta.content, pool, content_pool_refs)?;
    let mut history = Vec::with_capacity(meta.history.len());
    for entry in meta.history {
        history.push(HistoryEntry(Arc::new(Entry {
            before: unpack_content(entry.before, pool, content_pool_refs)?,
            after: unpack_content(entry.after, pool, content_pool_refs)?,
            commands: entry.commands,
            receipt: entry.receipt,
            operation_version: entry.operation_version,
        })));
    }
    Ok(Checkpoint {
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
    })
}

fn decode_v2_checkpoint(
    metadata_bytes: &[u8],
    pool: &[PolyMesh],
    blobs: &[Vec<u8>],
    content_pool_refs: &mut [bool],
) -> Result<Checkpoint> {
    let meta: BinaryCheckpointV2 = serde_json::from_slice(metadata_bytes)?;
    let mut history: Vec<HistoryEntry> = Vec::with_capacity(meta.history.len());
    for entry in meta.history {
        let before = match entry.before {
            Some(c) => unpack_content_v2(c, pool, blobs, content_pool_refs)?,
            None => {
                let prev = history.last().ok_or_else(|| {
                    DocumentError::Invalid(
                        "binary checkpoint initial history entry missing before content".into(),
                    )
                })?;
                prev.after.clone()
            }
        };
        let after = unpack_content_v2(entry.after, pool, blobs, content_pool_refs)?;
        let commands = unpack_commands(entry.commands, pool, blobs)?;
        let receipt = unpack_receipt(entry.receipt, Some(&after.outputs))?;
        history.push(HistoryEntry(Arc::new(Entry {
            before,
            after,
            commands,
            receipt,
            operation_version: entry.operation_version,
        })));
    }

    let content = match meta.content {
        Some(c) => unpack_content_v2(c, pool, blobs, content_pool_refs)?,
        None => {
            if meta.cursor > 0 {
                history
                    .get(meta.cursor - 1)
                    .ok_or_else(|| {
                        DocumentError::Invalid(
                            "binary checkpoint history cursor out of bounds".into(),
                        )
                    })?
                    .after
                    .clone()
            } else {
                history
                    .first()
                    .ok_or_else(|| {
                        DocumentError::Invalid("binary checkpoint missing content".into())
                    })?
                    .before
                    .clone()
            }
        }
    };

    let mut requests = BTreeMap::new();
    for (req_id, req) in meta.requests {
        let commands = match (req.commands_from_history, req.commands) {
            (Some(idx), None) => history
                .get(idx as usize)
                .ok_or_else(|| {
                    DocumentError::Invalid(
                        "binary checkpoint request history index out of range".into(),
                    )
                })?
                .commands
                .clone(),
            (None, Some(cmds)) => unpack_commands(cmds, pool, blobs)?,
            (Some(_), Some(_)) | (None, None) => {
                return Err(DocumentError::Invalid(
                    "binary checkpoint request must specify exactly one of commands or commands_from_history".into(),
                ));
            }
        };
        let receipt = match (req.receipt_from_history, req.receipt) {
            (Some(idx), None) => history
                .get(idx as usize)
                .ok_or_else(|| {
                    DocumentError::Invalid(
                        "binary checkpoint request receipt history index out of range".into(),
                    )
                })?
                .receipt
                .clone(),
            (None, Some(receipt)) => unpack_receipt(receipt, None)?,
            (Some(_), Some(_)) | (None, None) => {
                return Err(DocumentError::Invalid(
                    "binary checkpoint request must specify exactly one of receipt or receipt_from_history".into(),
                ));
            }
        };
        requests.insert(req_id, Request { commands, receipt });
    }

    Ok(Checkpoint {
        document_id: meta.document_id,
        schema: meta.schema,
        capabilities: meta.capabilities,
        revision: meta.revision,
        next_id: meta.next_id,
        content,
        history,
        cursor: meta.cursor,
        requests,
        retired_requests: meta.retired_requests,
        history_base_revision: meta.history_base_revision,
        dimension_target: meta.dimension_target,
    })
}

fn write_binary_atomic(bytes: &[u8], path: &Path) -> Result<()> {
    use std::io::Write as _;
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
            let mut blobs = BlobPool::new();
            let mut history = Vec::with_capacity(self.state.history.len());
            let mut history_by_request_id: BTreeMap<&str, usize> = BTreeMap::new();

            for (idx, entry) in self.state.history.iter().enumerate() {
                history_by_request_id.insert(entry.receipt.request_id.as_str(), idx);
                let before = if idx > 0
                    && content_bit_eq(&entry.before, &self.state.history[idx - 1].after)
                {
                    None
                } else {
                    Some(pack_content_v2_ref(&entry.before, &mut pool, &mut blobs)?)
                };
                let after = pack_content_v2_ref(&entry.after, &mut pool, &mut blobs)?;
                let commands = pack_commands_ref(&entry.commands, &mut pool, &mut blobs)?;
                let receipt = pack_receipt_ref(&entry.receipt, Some(&entry.after.outputs));
                history.push(BinaryEntryV2Ref {
                    before,
                    after,
                    commands,
                    receipt,
                    operation_version: entry.operation_version,
                });
            }

            let cursor_matches_history = if self.state.cursor > 0 {
                self.state
                    .history
                    .get(self.state.cursor - 1)
                    .is_some_and(|e| content_bit_eq(&self.state.content, &e.after))
            } else {
                self.state
                    .history
                    .first()
                    .is_some_and(|e| content_bit_eq(&self.state.content, &e.before))
            };
            let content = if cursor_matches_history {
                None
            } else {
                Some(pack_content_v2_ref(
                    &self.state.content,
                    &mut pool,
                    &mut blobs,
                )?)
            };

            let mut requests = BTreeMap::new();
            for (req_id, request) in &self.state.requests {
                let matched_history_idx = history_by_request_id.get(req_id.as_str()).copied();
                let commands_idx = matched_history_idx
                    .filter(|&idx| self.state.history[idx].commands == request.commands)
                    .map(|idx| to_u32_len(idx, "history index"))
                    .transpose()?;
                let receipt_idx = matched_history_idx
                    .filter(|&idx| self.state.history[idx].receipt == request.receipt)
                    .map(|idx| to_u32_len(idx, "history index"))
                    .transpose()?;
                let commands = match commands_idx {
                    Some(_) => None,
                    None => Some(pack_commands_ref(&request.commands, &mut pool, &mut blobs)?),
                };
                let receipt = match receipt_idx {
                    Some(_) => None,
                    None => Some(pack_receipt_ref(&request.receipt, None)),
                };
                requests.insert(
                    req_id.as_str(),
                    BinaryRequestRef {
                        commands_from_history: commands_idx,
                        commands,
                        receipt_from_history: receipt_idx,
                        receipt,
                    },
                );
            }

            let metadata = BinaryCheckpointV2Ref {
                document_id: &self.state.document_id,
                schema: self.state.schema,
                capabilities: &self.state.capabilities,
                revision: self.state.revision,
                next_id: self.state.next_id,
                content,
                history,
                cursor: self.state.cursor,
                requests,
                retired_requests: &self.state.retired_requests,
                history_base_revision: self.state.history_base_revision,
                dimension_target: self.state.dimension_target.as_ref(),
            };
            let metadata_json = serde_json::to_vec(&metadata)?;
            let metadata_len = to_u32_len(metadata_json.len(), "metadata length")?;
            let unique_meshes = pool.len();
            let mesh_count = to_u32_len(unique_meshes, "mesh pool count")?;
            let blob_count = to_u32_len(blobs.len(), "blob pool count")?;

            let total_len =
                HEADER_LEN + pool.data.len() + 4 + blobs.data.len() + 4 + metadata_json.len() + 8;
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
            push_u32(&mut out, blob_count);
            out.extend_from_slice(&blobs.data);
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

    /// Decode and fully validate a `GEOMBIN1` binary checkpoint (v1, v2, or v3).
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
            if version != VERSION_V1 && version != VERSION_V2 && version != VERSION {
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
            // Minimum encoded size of an empty PolyMesh:
            // - v1: 8 (next_id) + 5 * 4 (map counts) = 28 bytes
            // - v2/v3: 1 (next_id) + 5 * 1 (varint map counts) = 6 bytes
            let min_mesh_bytes = if version == VERSION_V1 { 28 } else { 6 };
            reader.check_count(mesh_count, min_mesh_bytes)?;
            let mut pool = Vec::with_capacity(mesh_count);
            for _ in 0..mesh_count {
                let mesh = if version == VERSION_V1 {
                    decode_mesh(&mut reader)?
                } else {
                    decode_mesh_v2(&mut reader)?
                };
                pool.push(mesh);
            }

            let blobs = if version == VERSION {
                let blob_count = reader.read_u32()? as usize;
                reader.check_count(blob_count, 4)?;
                let mut out_blobs = Vec::with_capacity(blob_count);
                for _ in 0..blob_count {
                    let blob_len = reader.read_u32()? as usize;
                    out_blobs.push(reader.read_bytes(blob_len)?.to_vec());
                }
                out_blobs
            } else {
                Vec::new()
            };

            let metadata_len = reader.read_u32()? as usize;
            let metadata_bytes = reader.read_bytes(metadata_len)?;
            if reader.remaining() != 0 {
                return Err(DocumentError::Invalid(
                    "trailing bytes in binary checkpoint".into(),
                ));
            }

            let mut content_pool_refs = vec![false; pool.len()];
            let mut state = match version {
                VERSION_V1 => decode_v1_checkpoint(metadata_bytes, &pool, &mut content_pool_refs)?,
                VERSION_V2 | VERSION => {
                    decode_v2_checkpoint(metadata_bytes, &pool, &blobs, &mut content_pool_refs)?
                }
                _ => unreachable!("version validated above"),
            };
            native::migrate_capabilities(&mut state)?;
            for (mesh, &needs_validation) in pool.iter().zip(&content_pool_refs) {
                if needs_validation {
                    mesh_model::validate(mesh).map_err(DocumentError::Model)?;
                    mesh_model::spatial::remember_validated_mesh(mesh);
                }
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
    use mesh_model::{OperationPlan, Primitive};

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

    fn encode_v1_for_test(doc: &Document) -> Vec<u8> {
        let mut pool = MeshPool::new();
        let content = pack_content_v1_ref(&doc.state.content, &mut pool).unwrap();
        let mut history = Vec::with_capacity(doc.state.history.len());
        for entry in &doc.state.history {
            history.push(BinaryEntryV1Ref {
                before: pack_content_v1_ref(&entry.before, &mut pool).unwrap(),
                after: pack_content_v1_ref(&entry.after, &mut pool).unwrap(),
                commands: &entry.commands,
                receipt: &entry.receipt,
                operation_version: entry.operation_version,
            });
        }
        let metadata = BinaryCheckpointV1Ref {
            document_id: &doc.state.document_id,
            schema: doc.state.schema,
            capabilities: &doc.state.capabilities,
            revision: doc.state.revision,
            next_id: doc.state.next_id,
            content,
            history,
            cursor: doc.state.cursor,
            requests: &doc.state.requests,
            retired_requests: &doc.state.retired_requests,
            history_base_revision: doc.state.history_base_revision,
            dimension_target: doc.state.dimension_target.as_ref(),
        };
        let metadata_json = serde_json::to_vec(&metadata).unwrap();
        let mut out = Vec::new();
        out.extend_from_slice(MAGIC);
        push_u32(&mut out, VERSION_V1);
        push_u32(&mut out, pool.len() as u32);
        out.extend_from_slice(&pool.data);
        push_u32(&mut out, metadata_json.len() as u32);
        out.extend_from_slice(&metadata_json);
        let checksum = fnv1a64_bytes(&out);
        push_u64(&mut out, checksum);
        out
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

        // 4) Bad versions (0 and 4)
        for bad in [0u32, 4u32] {
            let mut bad_ver = valid.clone();
            bad_ver[8..12].copy_from_slice(&bad.to_le_bytes());
            let err = Document::from_binary(&bad_ver).err().unwrap().to_string();
            assert!(
                err.contains("version"),
                "expected version error for {bad}, got: {err}"
            );
        }

        // 5) Truncated buffer (both shorter than header and mid-payload)
        assert!(Document::from_binary(&valid[..10]).is_err());
        assert!(Document::from_binary(&valid[..valid.len() - 1]).is_err());
        assert!(Document::from_binary(&[]).is_err());

        // 6) Oversized rejection on load_binary (directory is not a regular file)
        let dir_err = Document::load_binary(std::env::temp_dir()).err().unwrap();
        assert!(dir_err.to_string().contains("regular file"));
    }

    #[test]
    fn binary_checkpoint_decodes_legacy_v1_format_identically() {
        let mut exec = ReferenceExecutor;

        let mut cyl_doc = Document::new(PolyMesh::default()).unwrap();
        cyl_doc
            .apply(
                "cyl",
                vec![Operation::Primitive(Primitive::Cylinder {
                    radius: 0.5,
                    height: 2.0,
                    segments: 12,
                })],
                &mut exec,
            )
            .unwrap();
        let cyl_mesh = cyl_doc.mesh().clone();

        let mut doc = Document::new(PolyMesh::default()).unwrap();
        doc.apply(
            "req-box",
            vec![Operation::Primitive(Primitive::Box {
                size: [3.0, 3.0, 1.0],
            })],
            &mut exec,
        )
        .unwrap();
        doc.apply_commands(
            "req-diff",
            vec![Command::Operation {
                operation: Operation::BooleanSolid {
                    kind: BooleanKind::Difference,
                    operand: Box::new(cyl_mesh),
                    operand_roles: BTreeMap::new(),
                },
                output_prefix: None,
            }],
            &mut exec,
        )
        .unwrap();

        let v1_bytes = encode_v1_for_test(&doc);
        assert_eq!(u32_le(&v1_bytes[8..12]), VERSION_V1);

        let loaded_v1 = Document::from_binary(&v1_bytes).unwrap();
        assert!(loaded_v1.state == doc.state);
        assert_eq!(
            loaded_v1.to_compact_json().unwrap(),
            doc.to_compact_json().unwrap()
        );

        let (v2_bytes, _) = doc.to_binary().unwrap();
        assert_eq!(u32_le(&v2_bytes[8..12]), VERSION);
        assert!(
            v2_bytes.len() < v1_bytes.len(),
            "expected v2 ({} bytes) to be smaller than v1 ({} bytes)",
            v2_bytes.len(),
            v1_bytes.len()
        );
    }

    #[test]
    fn binary_v2_interns_boolean_operands_and_deduplicates_requests() {
        let mut exec = ReferenceExecutor;

        // Build operand 1: 24-segment cylinder along Z cleanly piercing the base box.
        let mut cyl_doc = Document::new(PolyMesh::default()).unwrap();
        cyl_doc
            .apply(
                "build-cyl",
                vec![Operation::Primitive(Primitive::Cylinder {
                    radius: 0.75,
                    height: 2.0,
                    segments: 24,
                })],
                &mut exec,
            )
            .unwrap();
        let cyl_mesh = cyl_doc.mesh().clone();
        let cyl_faces: Vec<FaceId> = cyl_mesh.faces.keys().copied().collect();

        // Build operand 2: offset box overlapping the base box away from the central bore.
        let mut box2_doc = Document::new(PolyMesh::default()).unwrap();
        box2_doc
            .apply(
                "build-box2",
                vec![Operation::Primitive(Primitive::Box {
                    size: [1.2, 1.2, 2.0],
                })],
                &mut exec,
            )
            .unwrap();
        let box2_verts: Vec<VertexId> = box2_doc.mesh().vertices.keys().copied().collect();
        box2_doc
            .apply(
                "move-box2",
                vec![Operation::Transform {
                    vertices: box2_verts,
                    matrix: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
                    offset: [1.8, 0.0, 0.0],
                }],
                &mut exec,
            )
            .unwrap();
        let box2_mesh = box2_doc.mesh().clone();

        // Multi-step BooleanSolid workflow: box -> minus 24-seg cylinder -> union second box.
        let mut doc = Document::new(PolyMesh::default()).unwrap();
        doc.apply(
            "req-base-box",
            vec![Operation::Primitive(Primitive::Box {
                size: [4.0, 4.0, 1.0],
            })],
            &mut exec,
        )
        .unwrap();
        doc.apply_commands(
            "req-diff-cyl",
            vec![Command::Operation {
                operation: Operation::BooleanSolid {
                    kind: BooleanKind::Difference,
                    operand: Box::new(cyl_mesh),
                    operand_roles: BTreeMap::from([("bore".into(), cyl_faces)]),
                },
                output_prefix: Some("bore_cut".into()),
            }],
            &mut exec,
        )
        .unwrap();
        doc.apply_commands(
            "req-union-box",
            vec![Command::Operation {
                operation: Operation::BooleanSolid {
                    kind: BooleanKind::Union,
                    operand: Box::new(box2_mesh),
                    operand_roles: BTreeMap::new(),
                },
                output_prefix: None,
            }],
            &mut exec,
        )
        .unwrap();

        let (bin, report) = doc.to_binary().unwrap();
        assert_eq!(u32_le(&bin[8..12]), VERSION);
        assert_eq!(report.bytes, bin.len() as u64);
        // 6 unique meshes: empty, base box, 24-seg cylinder operand, holed box,
        // second box operand, and final unioned solid.
        assert_eq!(report.unique_meshes, 6);

        let compact_json = doc.to_compact_json().unwrap();
        assert!(
            bin.len() * 5 < compact_json.len(),
            "expected v2 binary ({} bytes) to be at least 5x smaller than compact JSON ({} bytes)",
            bin.len(),
            compact_json.len()
        );

        let reopened = Document::from_binary(&bin).unwrap();
        assert_eq!(reopened.content(), doc.content());
        assert!(reopened.state.history == doc.state.history);
        assert_eq!(reopened.state.requests, doc.state.requests);
        assert_eq!(reopened.next_id(), doc.next_id());
        assert_eq!(reopened.revision(), doc.revision());
        assert!(reopened.state == doc.state);
        assert_eq!(reopened.to_compact_json().unwrap(), compact_json);

        // Also verify undo + branch (retained BooleanSolid request no longer in history).
        doc.undo().unwrap();
        let first_face = *doc.mesh().faces.keys().next().unwrap();
        doc.apply_commands(
            "req-branch-mat",
            vec![Command::Operation {
                operation: Operation::SetMaterial {
                    faces: vec![first_face],
                    material: 2,
                },
                output_prefix: None,
            }],
            &mut exec,
        )
        .unwrap();
        assert!(doc.state.requests.len() > doc.state.history.len());
        let (branched_bin, _) = doc.to_binary().unwrap();
        let reopened_branched = Document::from_binary(&branched_bin).unwrap();
        assert!(reopened_branched.state == doc.state);
        assert_eq!(
            reopened_branched.to_compact_json().unwrap(),
            doc.to_compact_json().unwrap()
        );
    }

    #[test]
    fn game_assets_transactional_undo_redo_discard_and_geombin_v3_roundtrip() {
        let mut doc = Document::new(PolyMesh::default()).unwrap();
        let mut exec = ReferenceExecutor;

        doc.apply(
            "req-box",
            vec![Operation::Primitive(Primitive::Box {
                size: [1.0, 2.0, 1.8],
            })],
            &mut exec,
        )
        .unwrap();
        let base_mesh = doc.mesh().clone();
        let rev_after_box = doc.revision();

        // Prepare + discard a sidecar mutation; published state must remain empty.
        let mut staged_assets = GameAssetState::default();
        staged_assets.materials.insert(
            0,
            Material {
                name: Some("discarded_mat".into()),
                ..Default::default()
            },
        );
        let staged = doc
            .prepare_game_assets("req-discarded", staged_assets, &mut exec)
            .unwrap();
        assert_eq!(staged.game_assets().materials.len(), 1);
        drop(staged);
        assert!(doc.game_assets().is_empty());
        assert_eq!(doc.revision(), rev_after_box);

        // Build full 9-field GameAssetState and commit transactionally.
        let next_rev = doc.revision() + 1;
        let bones =
            character_skin::preset_bones(&base_mesh, character_skin::RigPreset::Biped, None)
                .unwrap();
        let skin = character_skin::auto_bind(
            &base_mesh,
            next_rev,
            bones,
            &character_skin::AutoSkinOptions::default(),
        )
        .unwrap()
        .definition;
        let ragdoll = character_skin::fit_ragdoll_capsules(
            &base_mesh,
            &skin,
            &character_skin::RagdollOptions::default(),
        )
        .unwrap();
        let mut full = GameAssetState::default();
        full.materials.insert(
            0,
            Material {
                name: Some("steel".into()),
                base_color: [0.6, 0.65, 0.7, 1.0],
                metallic: 0.85,
                roughness: 0.25,
                ..Default::default()
            },
        );
        full.material_names.insert("steel".into(), 0);
        full.lods.push(DocumentLod {
            level: 1,
            target_triangles: 12,
            actual_triangles: 12,
            mesh: base_mesh.clone(),
            max_distance_error: 0.0,
            max_normal_error_deg: 0.0,
            source_revision: next_rev,
        });
        full.colliders.push(DocumentCollider {
            name: "UCX_box_0".into(),
            kind: "box".into(),
            mesh: base_mesh.clone(),
            bounds: ([-0.5, -1.0, -0.9], [0.5, 1.0, 0.9]),
            source_revision: next_rev,
        });
        full.embedded_textures.insert(
            "albedo.png".into(),
            vec![0x89, b'P', b'N', b'G', 1, 2, 3, 4],
        );
        full.high_poly_source = Some(base_mesh.clone());
        full.character_skin = Some(skin);
        full.character_ragdoll = Some(ragdoll);
        full.character_sockets.push(PackSocket {
            name: "hand_r_grip".into(),
            bone_index: 0,
            bone_name: "hips".into(),
            local_translation: [0.1, 0.2, 0.3],
            local_rotation_quat: [0.0, 0.0, 0.0, 1.0],
        });

        doc.apply_game_assets("req-assets", full.clone(), &mut exec)
            .unwrap();
        assert_eq!(doc.game_assets(), &full);
        assert_eq!(doc.content_revision(), next_rev);

        // GEOMBIN1 v3 roundtrip preserves all 9 fields losslessly.
        let (bin_v3, report) = doc.to_binary().unwrap();
        assert_eq!(u32_le(&bin_v3[8..12]), VERSION);
        assert_eq!(report.unique_meshes, 2); // empty + base_mesh deduplicated across lod/collider/high_poly
        let reopened_bin = Document::from_binary(&bin_v3).unwrap();
        assert_eq!(reopened_bin.game_assets(), &full);
        assert_eq!(reopened_bin.content_revision(), next_rev);

        // JSON checkpoint roundtrip preserves all 9 fields losslessly.
        let json_str = doc.to_compact_json().unwrap();
        let reopened_json = Document::from_json(&json_str).unwrap();
        assert_eq!(reopened_json.game_assets(), &full);

        // Undo atomically reverts all transactional sidecar fields while preserving high_poly_source
        // for high-to-low baking workflows; redo restores them with content_revision intact.
        doc.undo().unwrap();
        let after_undo = doc.game_assets();
        assert!(after_undo.materials.is_empty());
        assert!(after_undo.material_names.is_empty());
        assert!(after_undo.lods.is_empty());
        assert!(after_undo.colliders.is_empty());
        assert!(after_undo.embedded_textures.is_empty());
        assert!(after_undo.character_skin.is_none());
        assert!(after_undo.character_ragdoll.is_none());
        assert!(after_undo.character_sockets.is_empty());
        assert!(after_undo.high_poly_source.is_some());
        assert_eq!(doc.content_revision(), rev_after_box);
        doc.redo().unwrap();
        assert_eq!(doc.game_assets(), &full);
        assert_eq!(doc.content_revision(), next_rev);
        doc.set_high_poly_source(None);
        assert!(doc.game_assets().high_poly_source.is_none());
    }
}
