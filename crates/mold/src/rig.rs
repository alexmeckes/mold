//! Zero-parse GPU skinning buffers for Kiln and Primitive engines.

use crate::{
    EngineAsset, Model,
    error::{MoldError, Result},
};
use mesh_model::{
    FaceId, PolyMesh, VertexId,
    character_skin::{
        self, Bone, CharacterAuditOptions, CharacterAuditReport, Clip, Definition,
        MirrorWeightsOptions, MirrorWeightsReport, Pose, RagdollOptions, RagdollSpec,
        RootMotionDelta, WeightTransferOptions, WeightTransferReport,
    },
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

/// Direct GPU-ready dense morph target deltas aligned 1:1 with `SkinnedEngineAsset::asset.lod0.positions`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EngineMorphTarget {
    pub name: String,
    pub position_deltas: Vec<[f32; 3]>,
    pub normal_deltas: Vec<[f32; 3]>,
}

/// Complete engine-ready skinned asset combining [`EngineAsset`] GPU buffers with 1:1 aligned
/// `joints` and `weights` streams, skeleton hierarchy, morph targets, and keyframed animation clips.
#[derive(Clone, Debug)]
pub struct SkinnedEngineAsset {
    pub asset: EngineAsset,
    pub bones: Vec<EngineBone>,
    /// One `[u16; 4]` joint-index tuple per vertex in `asset.lod0.positions`, aligned 1:1.
    pub joints: Vec<[u16; 4]>,
    /// One `[f32; 4]` normalized weight tuple per vertex in `asset.lod0.positions`, aligned 1:1.
    pub weights: Vec<[f32; 4]>,
    pub morph_targets: Vec<EngineMorphTarget>,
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
    // `(position, normal, uv, tangent, color)` bit-key deduplication so every vertex aligns 1:1
    // with `asset.lod0.positions`.
    mesh_model::validate(mesh)?;
    let (normals, face_tris) = mesh_model::shading::corner_normals_with_face_triangles(mesh)?;
    let tri_tangents = mesh_model::game::export::tangents(mesh)?;
    let has_colors = !mesh.game_attributes.colors.is_empty();

    let mut groups: BTreeMap<u32, Vec<(usize, FaceId, [usize; 3])>> = BTreeMap::new();
    for (tri_idx, (face_id, corners)) in face_tris.into_iter().enumerate() {
        let slot = mesh.faces[&face_id].material;
        groups
            .entry(slot)
            .or_default()
            .push((tri_idx, face_id, corners));
    }

    type VertexKey = ([u32; 3], [u32; 3], [u32; 2], [u32; 4], [u32; 4]);

    let expected_len = asset.lod0.positions.len();
    let mut joints = Vec::with_capacity(expected_len);
    let mut weights = Vec::with_capacity(expected_len);

    // Prepare dense per-vertex position deltas and per-triangle corner normals only when
    // morph targets are present so meshes without morph targets incur zero overhead.
    type MorphSource = (Vec<[f32; 3]>, Vec<[[f32; 3]; 3]>);
    let mut morph_sources: Vec<MorphSource> = Vec::with_capacity(def.morph_targets.len());
    let mut morph_targets: Vec<EngineMorphTarget> = Vec::with_capacity(def.morph_targets.len());
    if !def.morph_targets.is_empty() {
        let v_count = mesh.vertices.len();
        for target in &def.morph_targets {
            let mut dense_pos = vec![[0.0_f32; 3]; v_count];
            for delta in &target.deltas {
                let idx = delta.vertex as usize;
                if idx >= v_count {
                    return Err(MoldError::InvalidArgument(format!(
                        "morph target '{}' vertex index {idx} out of bounds ({v_count})",
                        target.name
                    )));
                }
                dense_pos[idx] = delta.offset;
            }
            let unit_pose = Pose {
                morph_weights: BTreeMap::from([(target.name.clone(), 1.0)]),
                ..Pose::default()
            };
            let deformed =
                character_skin::deform(mesh, def.binding.source_revision, def, &unit_pose)?;
            if deformed.corner_normals.len() != normals.len() {
                return Err(MoldError::InvalidArgument(format!(
                    "morph target '{}' corner normal count ({}) does not match rest mesh ({})",
                    target.name,
                    deformed.corner_normals.len(),
                    normals.len()
                )));
            }
            morph_sources.push((dense_pos, deformed.corner_normals));
            morph_targets.push(EngineMorphTarget {
                name: target.name.clone(),
                position_deltas: Vec::with_capacity(expected_len),
                normal_deltas: Vec::with_capacity(expected_len),
            });
        }
    }

    for tris in groups.into_values() {
        let mut seen: HashSet<VertexKey> = HashSet::with_capacity(tris.len() * 2);
        for (tri_idx, face_id, corners) in tris {
            let face = &mesh.faces[&face_id];
            let face_colors = if has_colors {
                mesh.game_attributes.colors.get(&face_id)
            } else {
                None
            };
            for (k, corner) in corners.into_iter().enumerate() {
                let vid = face.vertices[corner];
                let pos = mesh.vertices[&vid];
                let norm = normals[tri_idx][k];
                let uv = face.corner_uvs[corner];
                let tan = tri_tangents[tri_idx][k];
                let color = if has_colors {
                    face_colors
                        .and_then(|v| v.get(corner).copied())
                        .unwrap_or([1.0, 1.0, 1.0, 1.0])
                } else {
                    [0.0; 4]
                };

                let key: VertexKey = (
                    pos.map(f32::to_bits),
                    norm.map(f32::to_bits),
                    uv.map(f32::to_bits),
                    tan.map(f32::to_bits),
                    if has_colors {
                        color.map(f32::to_bits)
                    } else {
                        [0u32; 4]
                    },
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
                    for ((dense_pos, morph_normals), dst) in
                        morph_sources.iter().zip(morph_targets.iter_mut())
                    {
                        dst.position_deltas.push(dense_pos[v_ord]);
                        let mn = morph_normals[tri_idx][k];
                        dst.normal_deltas
                            .push([mn[0] - norm[0], mn[1] - norm[1], mn[2] - norm[2]]);
                    }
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
    for mt in &morph_targets {
        if mt.position_deltas.len() != expected_len || mt.normal_deltas.len() != expected_len {
            return Err(MoldError::InvalidArgument(format!(
                "morph target '{}' vertex buffer length mismatch: pos={}, norm={}, positions={expected_len}",
                mt.name,
                mt.position_deltas.len(),
                mt.normal_deltas.len()
            )));
        }
    }

    Ok(SkinnedEngineAsset {
        asset,
        bones,
        joints,
        weights,
        morph_targets,
        clips: def.clips.clone(),
    })
}

impl Model {
    /// Auto-fit tight rest-space ragdoll/hitbox capsules and anatomical joint limits for every bone
    /// on this rigged model.
    pub fn fit_ragdoll(&self, options: RagdollOptions) -> Result<RagdollSpec> {
        let def = self.skin.as_ref().ok_or_else(|| {
            MoldError::InvalidArgument(
                "fit_ragdoll requires a rigged model; call auto_rig or auto_rig_preset first"
                    .into(),
            )
        })?;
        self.with_validated_mesh(|| {
            character_skin::validate(self.mesh(), self.revision(), def)?;
            Ok(character_skin::fit_ragdoll_capsules(
                self.mesh(),
                def,
                &options,
            )?)
        })
    }

    /// Resample and blend two named animation clips (`clip_a` and `clip_b`) at uniform blend factor
    /// `alpha` (`0.0..=1.0`) into a new or replaced clip named `out_name` with `sample_count >= 2`
    /// keyframes.
    pub fn blend_clips(
        &mut self,
        clip_a: &str,
        clip_b: &str,
        alpha: f32,
        out_name: impl Into<String>,
        sample_count: usize,
    ) -> Result<&mut Self> {
        let def = self.skin.as_ref().ok_or_else(|| {
            MoldError::InvalidArgument(
                "blend_clips requires a rigged model; call auto_rig or auto_rig_preset first"
                    .into(),
            )
        })?;
        let next_def = self.with_validated_mesh(|| {
            character_skin::validate(self.mesh(), self.revision(), def)?;
            let a = def.clips.iter().find(|c| c.name == clip_a).ok_or_else(|| {
                MoldError::InvalidArgument(format!(
                    "blend_clips could not find source clip '{clip_a}'"
                ))
            })?;
            let b = def.clips.iter().find(|c| c.name == clip_b).ok_or_else(|| {
                MoldError::InvalidArgument(format!(
                    "blend_clips could not find source clip '{clip_b}'"
                ))
            })?;
            let out_name = out_name.into();
            let blended = character_skin::blend_clips_to_clip(
                &def.bones,
                a,
                b,
                alpha,
                out_name.clone(),
                sample_count,
            )?;
            let mut next_def = def.clone();
            if let Some(existing) = next_def.clips.iter_mut().find(|c| c.name == out_name) {
                *existing = blended;
            } else {
                next_def.clips.push(blended);
            }
            character_skin::validate(self.mesh(), self.revision(), &next_def)?;
            Ok(next_def)
        })?;
        self.skin = Some(next_def);
        Ok(self)
    }

    /// Extract root-bone displacement from the named clip, replace it on this model with the
    /// horizontal-locked in-place clip, and return the extracted [`RootMotionDelta`].
    pub fn extract_root_motion(
        &mut self,
        clip_name: &str,
        root_bone_index: usize,
    ) -> Result<RootMotionDelta> {
        let def = self.skin.as_ref().ok_or_else(|| {
            MoldError::InvalidArgument(
                "extract_root_motion requires a rigged model; call auto_rig or auto_rig_preset first"
                    .into(),
            )
        })?;
        let (next_def, motion) = self.with_validated_mesh(|| {
            character_skin::validate(self.mesh(), self.revision(), def)?;
            let clip = def
                .clips
                .iter()
                .find(|c| c.name == clip_name)
                .ok_or_else(|| {
                    MoldError::InvalidArgument(format!(
                        "extract_root_motion could not find clip '{clip_name}'"
                    ))
                })?;
            let extracted = character_skin::extract_root_motion(clip, root_bone_index)?;
            let mut next_def = def.clone();
            if let Some(existing) = next_def.clips.iter_mut().find(|c| c.name == clip_name) {
                *existing = extracted.in_place_clip;
            }
            character_skin::validate(self.mesh(), self.revision(), &next_def)?;
            Ok((next_def, extracted.motion))
        })?;
        self.skin = Some(next_def);
        Ok(motion)
    }

    /// Transfer normalized skin weights (and optionally animation clips) from a rigged
    /// `source_body` model onto this garment/overlay model.
    pub fn transfer_skin_weights_from(
        &mut self,
        source_body: &Model,
        options: WeightTransferOptions,
    ) -> Result<WeightTransferReport> {
        let source_skin = source_body.skin.as_ref().ok_or_else(|| {
            MoldError::InvalidArgument(
                "transfer_skin_weights_from requires a rigged source_body; call auto_rig or auto_rig_preset first"
                    .into(),
            )
        })?;
        let (def, report) = mesh_model::spatial::with_intersection_audit_reuse(|| {
            if !source_body.has_alpha_mask_material() {
                mesh_model::spatial::remember_validated_mesh(source_body.mesh());
            }
            if !self.has_alpha_mask_material() {
                mesh_model::spatial::remember_validated_mesh(self.mesh());
            }
            Ok::<_, MoldError>(character_skin::transfer_skin_weights(
                source_body.mesh(),
                source_skin,
                self.mesh(),
                self.revision(),
                &options,
            )?)
        })?;
        self.skin = Some(def);
        Ok(report)
    }

    /// Rigidly bind 100% of this model's vertices (`weight = 1.0`) to the named bone in `bones`
    /// for rigid armor, helmets, pauldrons, or held props.
    pub fn attach_rigid_to_bone(&mut self, bones: &[Bone], bone_name: &str) -> Result<&mut Self> {
        let def = self.with_validated_mesh(|| {
            Ok(character_skin::attach_rigid_to_bone_by_name(
                self.mesh(),
                bones,
                bone_name,
                self.revision(),
            )?)
        })?;
        self.skin = Some(def);
        Ok(self)
    }

    /// Mirror skin weights across the `X = 0` symmetry plane, swapping paired L/R bones and
    /// averaging centerline vertices.
    pub fn mirror_skin_weights(
        &mut self,
        options: MirrorWeightsOptions,
    ) -> Result<MirrorWeightsReport> {
        let def = self.skin.as_ref().ok_or_else(|| {
            MoldError::InvalidArgument(
                "mirror_skin_weights requires a rigged model; call auto_rig or auto_rig_preset first"
                    .into(),
            )
        })?;
        let (mirrored, report) = self.with_validated_mesh(|| {
            character_skin::validate(self.mesh(), self.revision(), def)?;
            Ok(character_skin::mirror_skin_weights(
                self.mesh(),
                def,
                &options,
            )?)
        })?;
        self.skin = Some(mirrored);
        Ok(report)
    }

    /// Mirror an existing named morph target across `X = 0` (`dx -> -dx`, preserving `dy, dz`)
    /// and register or replace it under `out_name` on this model's skin definition.
    pub fn mirror_morph_target(
        &mut self,
        source_name: &str,
        out_name: impl Into<String>,
        center_tolerance: f32,
    ) -> Result<&mut Self> {
        let def = self.skin.as_ref().ok_or_else(|| {
            MoldError::InvalidArgument(
                "mirror_morph_target requires a rigged model; call auto_rig or auto_rig_preset first"
                    .into(),
            )
        })?;
        let next_def = self.with_validated_mesh(|| {
            character_skin::validate(self.mesh(), self.revision(), def)?;
            let source_target = def
                .morph_targets
                .iter()
                .find(|m| m.name == source_name)
                .ok_or_else(|| {
                    MoldError::InvalidArgument(format!(
                        "mirror_morph_target could not find morph target '{source_name}'"
                    ))
                })?;
            let mirrored = character_skin::mirror_morph_target(
                self.mesh(),
                source_target,
                out_name,
                center_tolerance,
            )?;
            let mut next_def = def.clone();
            character_skin::add_or_replace_morph_target(
                self.mesh(),
                self.revision(),
                &mut next_def,
                mirrored,
            )?;
            Ok(next_def)
        })?;
        self.skin = Some(next_def);
        Ok(self)
    }

    /// Run a quantitative character readiness audit covering proportions, `Z = 0` grounding,
    /// `X = 0` symmetry, watertightness, skin weights, clip deformation stress, and optional
    /// garment poke-through against `reference_body`.
    pub fn audit_character(
        &self,
        reference_body: Option<&Model>,
        options: CharacterAuditOptions,
    ) -> Result<CharacterAuditReport> {
        self.with_validated_mesh(|| {
            if let Some(ref_body) = reference_body
                && !ref_body.has_alpha_mask_material()
            {
                mesh_model::spatial::remember_validated_mesh(ref_body.mesh());
            }
            Ok(character_skin::audit_character(
                self.mesh(),
                self.skin.as_ref(),
                reference_body.map(Model::mesh),
                &options,
            )?)
        })
    }

    /// Evaluate bind-space morph targets and 4-bone linear-blend skinning for visual preview
    /// rendering at an optional clip timestamp and morph-weight map, returning a deformed
    /// [`PolyMesh`] without mutating this model.
    pub fn deform_for_preview(
        &self,
        clip_name: Option<&str>,
        clip_time: Option<f32>,
        morph_weights: &BTreeMap<String, f32>,
    ) -> Result<PolyMesh> {
        let def = self.skin.as_ref().ok_or_else(|| {
            MoldError::InvalidArgument(
                "deform_for_preview requires a rigged model; call auto_rig or auto_rig_preset first"
                    .into(),
            )
        })?;
        self.with_validated_mesh(|| {
            character_skin::validate(self.mesh(), self.revision(), def)?;
            Ok(character_skin::evaluate_skinned_mesh_for_preview(
                self.mesh(),
                def,
                clip_name,
                clip_time,
                morph_weights,
            )?)
        })
    }
}

#[cfg(test)]
mod tests {
    use crate::{AnimationPreset, AutoSkinOptions, Model, MorphDelta, MorphPreset, RigPreset};

    #[test]
    fn skinned_engine_asset_builds_dense_aligned_morph_targets_and_procedural_clips() {
        let mut model = Model::box_solid([1.0, 1.0, 2.0])
            .unwrap()
            .subdivide(2)
            .unwrap()
            .auto_rig_preset(RigPreset::SpineChain, Some(4), AutoSkinOptions::default())
            .unwrap();

        let no_morph_asset = model.to_skinned_engine_asset("no_morphs").unwrap();
        assert!(no_morph_asset.morph_targets.is_empty());

        let deformed_copy = Model::box_solid([1.0, 1.0, 2.0])
            .unwrap()
            .subdivide(2)
            .unwrap()
            .scale([1.05, 1.05, 1.08])
            .unwrap();

        let v0 = *model.mesh().vertices.values().next().unwrap();
        let nudge = [v0[0] * 0.02, v0[1] * 0.02, v0[2] * 0.02];

        model
            .add_procedural_clip(AnimationPreset::WindSway, 2.0, 1.0, None)
            .unwrap()
            .add_procedural_morph_target(MorphPreset::Inflate, "inflate", 0.8)
            .unwrap()
            .add_procedural_morph_target(MorphPreset::DamageDent, "dent", 1.0)
            .unwrap()
            .add_morph_target_from_mesh(deformed_copy.mesh(), "scaled", 1e-5)
            .unwrap()
            .add_morph_target_deltas(
                "nudge_v0",
                vec![MorphDelta {
                    vertex: 0,
                    offset: nudge,
                }],
            )
            .unwrap();

        let skinned = model.to_skinned_engine_asset("hero_prop").unwrap();
        let v_count = skinned.asset.lod0.positions.len();
        assert_eq!(skinned.joints.len(), v_count);
        assert_eq!(skinned.weights.len(), v_count);
        assert_eq!(skinned.clips.len(), 1);
        assert_eq!(skinned.clips[0].name, "wind_sway");
        assert_eq!(skinned.morph_targets.len(), 4);
        for mt in &skinned.morph_targets {
            assert_eq!(mt.position_deltas.len(), v_count);
            assert_eq!(mt.normal_deltas.len(), v_count);
            assert!(
                mt.position_deltas
                    .iter()
                    .any(|d| d[0] != 0.0 || d[1] != 0.0 || d[2] != 0.0),
                "morph target {} should have non-zero dense position deltas",
                mt.name
            );
        }
    }

    #[test]
    fn hero_biped_22bone_rig_skinned_asset_and_ragdoll() {
        let mut model = Model::box_solid([1.6, 0.7, 1.8])
            .unwrap()
            .subdivide(2)
            .unwrap()
            .auto_rig_preset(RigPreset::HeroBiped, None, AutoSkinOptions::default())
            .unwrap();

        model
            .add_procedural_clip(AnimationPreset::IdleBreathe, 2.0, 0.8, None)
            .unwrap()
            .add_procedural_clip(AnimationPreset::WalkCycle, 1.2, 0.65, None)
            .unwrap()
            .add_procedural_morph_target(MorphPreset::Smile, "smile", 0.75)
            .unwrap();

        let skinned = model.to_skinned_engine_asset("hero_22").unwrap();
        assert_eq!(skinned.bones.len(), 22);
        assert_eq!(skinned.joints.len(), skinned.asset.lod0.positions.len());
        assert_eq!(skinned.weights.len(), skinned.asset.lod0.positions.len());
        assert_eq!(skinned.clips.len(), 2);
        assert_eq!(skinned.morph_targets.len(), 1);
        for required in [
            "root",
            "spine",
            "chest",
            "neck",
            "head",
            "jaw",
            "eye_l",
            "eye_r",
            "clavicle_l",
            "hand_l",
            "clavicle_r",
            "hand_r",
            "leg_l",
            "shin_l",
            "foot_l",
            "leg_r",
            "shin_r",
            "foot_r",
        ] {
            assert!(
                skinned.bones.iter().any(|b| b.name == required),
                "HeroBiped missing bone '{required}'"
            );
        }

        let ragdoll = model.fit_ragdoll(crate::RagdollOptions::default()).unwrap();
        assert_eq!(ragdoll.capsules.len(), 22);
        assert!(ragdoll.total_mass_kg > 0.0 && ragdoll.total_mass_kg.is_finite());
    }
}
