//! Zero-parse GPU skinning buffers for Kiln and Primitive engines.

use crate::{
    EngineAsset,
    error::{MoldError, Result},
};
use mesh_model::{
    FaceId, PolyMesh, VertexId,
    character_skin::{self, Clip, Definition},
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};

/// Direct GPU-ready bone metadata and column-major 4x4 inverse bind matrix.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EngineBone {
    pub index: u32,
    pub name: String,
    pub parent: Option<u32>,
    pub rest_translation: [f32; 3],
    pub rest_rotation: [[f32; 3]; 3],
    pub inverse_bind_matrix: [f32; 16],
}

/// Complete engine-ready skinned asset combining [`EngineAsset`] GPU buffers with 1:1 aligned
/// `joints` and `weights` streams, skeleton hierarchy, and keyframed animation clips.
#[derive(Clone, Debug)]
pub struct SkinnedEngineAsset {
    pub asset: EngineAsset,
    pub bones: Vec<EngineBone>,
    /// One `[u16; 4]` joint-index tuple per vertex in `asset.lod0.positions`, aligned 1:1.
    pub joints: Vec<[u16; 4]>,
    /// One `[f32; 4]` normalized weight tuple per vertex in `asset.lod0.positions`, aligned 1:1.
    pub weights: Vec<[f32; 4]>,
    pub clips: Vec<Clip>,
}

/// Build a [`SkinnedEngineAsset`] whose `joints` and `weights` streams match the exact
/// material-grouped, per-group vertex-deduplicated ordering of `asset.lod0.positions`.
pub(crate) fn build_skinned_engine_asset(
    mesh: &PolyMesh,
    asset: EngineAsset,
    def: &Definition,
) -> Result<SkinnedEngineAsset> {
    if mesh.faces.is_empty() || mesh.vertices.is_empty() {
        return Err(MoldError::InvalidArgument(
            "cannot build SkinnedEngineAsset from an empty mesh".into(),
        ));
    }
    if def.weights.len() != mesh.vertices.len() {
        return Err(MoldError::InvalidArgument(format!(
            "skin weight count ({}) does not match mesh vertex count ({})",
            def.weights.len(),
            mesh.vertices.len()
        )));
    }

    let inv_binds = character_skin::inverse_bind_matrices(def);
    if inv_binds.len() != def.bones.len() {
        return Err(MoldError::InvalidArgument(format!(
            "inverse bind matrix count ({}) does not match bone count ({})",
            inv_binds.len(),
            def.bones.len()
        )));
    }

    let mut bones = Vec::with_capacity(def.bones.len());
    for (idx, (bone, inverse_bind_matrix)) in def.bones.iter().zip(inv_binds).enumerate() {
        let index = u32::try_from(idx)
            .map_err(|_| MoldError::InvalidArgument("skeleton bone index exceeds u32".into()))?;
        bones.push(EngineBone {
            index,
            name: bone.name.clone(),
            parent: bone.parent,
            rest_translation: bone.rest_local.translation,
            rest_rotation: bone.rest_local.rotation,
            inverse_bind_matrix,
        });
    }

    // `def.weights` is indexed in ascending `VertexId` order.
    let vertex_ordinals: HashMap<VertexId, usize> = mesh
        .vertices
        .keys()
        .enumerate()
        .map(|(ordinal, &vid)| (vid, ordinal))
        .collect();

    let mut packed_skin = Vec::with_capacity(def.weights.len());
    for (v_idx, influences) in def.weights.iter().enumerate() {
        if influences.is_empty() || influences.len() > 4 {
            return Err(MoldError::InvalidArgument(format!(
                "vertex {v_idx} must have 1..=4 skin influences (got {})",
                influences.len()
            )));
        }
        let mut j = [0u16; 4];
        let mut w = [0.0_f32; 4];
        for (slot, inf) in influences.iter().enumerate() {
            j[slot] = u16::try_from(inf.bone).map_err(|_| {
                MoldError::InvalidArgument(format!(
                    "vertex {v_idx} bone index {} exceeds u16 GPU joint limit",
                    inf.bone
                ))
            })?;
            w[slot] = inf.weight;
        }
        packed_skin.push((j, w));
    }

    // Mirror `crate::engine::build_engine_mesh` exact material-grouped traversal and per-group
    // `(position, normal, uv, tangent)` bit-key deduplication so every vertex aligns 1:1 with
    // `asset.lod0.positions`.
    mesh_model::validate(mesh)?;
    let (normals, face_tris) = mesh_model::shading::corner_normals_with_face_triangles(mesh)?;
    let tri_tangents = mesh_model::game::export::tangents(mesh)?;

    let mut groups: BTreeMap<u32, Vec<(usize, FaceId, [usize; 3])>> = BTreeMap::new();
    for (tri_idx, (face_id, corners)) in face_tris.into_iter().enumerate() {
        let slot = mesh.faces[&face_id].material;
        groups
            .entry(slot)
            .or_default()
            .push((tri_idx, face_id, corners));
    }

    type VertexKey = ([u32; 3], [u32; 3], [u32; 2], [u32; 4]);

    let expected_len = asset.lod0.positions.len();
    let mut joints = Vec::with_capacity(expected_len);
    let mut weights = Vec::with_capacity(expected_len);

    for tris in groups.into_values() {
        let mut seen: HashSet<VertexKey> = HashSet::with_capacity(tris.len() * 2);
        for (tri_idx, face_id, corners) in tris {
            let face = &mesh.faces[&face_id];
            for (k, corner) in corners.into_iter().enumerate() {
                let vid = face.vertices[corner];
                let pos = mesh.vertices[&vid];
                let norm = normals[tri_idx][k];
                let uv = face.corner_uvs[corner];
                let tan = tri_tangents[tri_idx][k];

                let key: VertexKey = (
                    pos.map(f32::to_bits),
                    norm.map(f32::to_bits),
                    uv.map(f32::to_bits),
                    tan.map(f32::to_bits),
                );
                if seen.insert(key) {
                    let out_idx = joints.len();
                    let expected_pos = asset.lod0.positions.get(out_idx).ok_or_else(|| {
                        MoldError::InvalidArgument(
                            "skinned vertex buffer length mismatch with EngineAsset::lod0".into(),
                        )
                    })?;
                    if expected_pos.map(f32::to_bits) != pos.map(f32::to_bits) {
                        return Err(MoldError::InvalidArgument(
                            "skinned vertex buffer ordering mismatch with EngineAsset::lod0".into(),
                        ));
                    }
                    let v_ord = vertex_ordinals[&vid];
                    let (j, w) = packed_skin[v_ord];
                    joints.push(j);
                    weights.push(w);
                }
            }
        }
    }

    if joints.len() != expected_len || weights.len() != expected_len {
        return Err(MoldError::InvalidArgument(format!(
            "skinned vertex buffer length mismatch: joints={}, weights={}, positions={expected_len}",
            joints.len(),
            weights.len()
        )));
    }

    Ok(SkinnedEngineAsset {
        asset,
        bones,
        joints,
        weights,
        clips: def.clips.clone(),
    })
}
