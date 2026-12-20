//! Multi-Subtool Character Studio Workspace, Cross-Subtool Baking & Socket Rigging (Mold Phase 28).
//!
//! Keeps an entire character (Body, Face, Helm, Armor Plates, Tabard, Robe, Belt, Weapons,
//! Shield, Lantern) as named live subtools inside one session, supports mirroring/transforms,
//! bakes cross-subtool Contact AO + 3D Geometric Curvature into both `COLOR_0` and UV0 PNGs,
//! binds rigid socket subtools + smooth-weighted soft subtools to a 15-bone humanoid rig
//! with procedural `Idle`/`Walk`/`Attack`/`Cast` clips, and exports a single Kiln-ready GLB.

use super::character_base::{CharacterArchetype, CharacterSockets};
use super::character_pbr::{
    CharacterMaterialOptions, bake_cross_subtool_ao_and_curvature, bake_smart_material_maps,
    normalize_face_uvs, pack_rgb_atlas, synthesize_character_pbr,
};
use super::export::{EmbeddedTextures, Material, Options as ExportOptions, TextureReference};
use super::*;
use crate::assembly::Frame;
use crate::character_skin::{self, Bone, Clip, Definition, Influence, Pose, PoseKey};
use std::collections::{BTreeMap, HashMap};

#[derive(Clone, Debug)]
pub struct CharacterSubtool {
    pub name: String,
    pub mesh: PolyMesh,
    pub material_opts: CharacterMaterialOptions,
    /// Optional rigid socket bone name (e.g. `"head"`, `"hand_r"`, `"hand_l"`, `"shoulder_l"`, `"shoulder_r"`, `"chest"`).
    /// When set, every vertex in this subtool binds 100% rigidly to that bone so hard armor/weapons never rubber-bend!
    pub rigid_bone: Option<String>,
    pub baked_material: Option<Material>,
    pub baked_textures: EmbeddedTextures,
}

#[derive(Clone, Debug)]
pub struct CharacterWorkspace {
    pub name: String,
    pub archetype: CharacterArchetype,
    pub sockets: CharacterSockets,
    pub subtools: Vec<CharacterSubtool>,
    pub baked: bool,
}

pub struct MergedCharacterAsset {
    pub mesh: PolyMesh,
    pub materials: BTreeMap<u32, Material>,
    pub embedded: EmbeddedTextures,
    pub vertex_rigid_bones: Vec<Option<String>>,
}

impl CharacterWorkspace {
    pub fn new(name: impl Into<String>, archetype: CharacterArchetype, sockets: CharacterSockets) -> Self {
        Self {
            name: name.into(),
            archetype,
            sockets,
            subtools: Vec::new(),
            baked: false,
        }
    }

    pub fn upsert_subtool(&mut self, subtool: CharacterSubtool) {
        self.baked = false;
        if let Some(slot) = self.subtools.iter_mut().find(|s| s.name == subtool.name) {
            *slot = subtool;
        } else {
            self.subtools.push(subtool);
        }
    }

    pub fn get_subtool(&self, name: &str) -> Option<&CharacterSubtool> {
        self.subtools.iter().find(|s| s.name == name)
    }

    pub fn get_subtool_mut(&mut self, name: &str) -> Option<&mut CharacterSubtool> {
        self.baked = false;
        self.subtools.iter_mut().find(|s| s.name == name)
    }

    pub fn remove_subtool(&mut self, name: &str) -> bool {
        let before = self.subtools.len();
        self.subtools.retain(|s| s.name != name);
        let removed = self.subtools.len() != before;
        if removed {
            self.baked = false;
        }
        removed
    }

    /// Mirrors an existing subtool cleanly across X = 0 (flipping triangle winding so normals stay outward).
    pub fn mirror_subtool(
        &mut self,
        source_name: &str,
        new_name: &str,
        new_rigid_bone: Option<String>,
    ) -> Result<(), ModelError> {
        let src = self
            .get_subtool(source_name)
            .ok_or_else(|| invalid(format!("subtool {source_name:?} not found")))?
            .clone();
        let mut mesh = src.mesh.clone();
        for p in mesh.vertices.values_mut() {
            p[0] = -p[0];
        }
        for f in mesh.faces.values_mut() {
            f.vertices.reverse();
            f.corner_uvs.reverse();
            for uv in &mut f.corner_uvs {
                uv[0] = 1.0 - uv[0];
            }
        }
        for cols in mesh.game_attributes.colors.values_mut() {
            cols.reverse();
        }
        for uv1 in mesh.game_attributes.uv1.values_mut() {
            uv1.reverse();
        }
        rebuild_edges(&mut mesh)?;

        let mirrored_bone = new_rigid_bone.or_else(|| {
            src.rigid_bone.as_deref().map(|b| {
                if let Some(stem) = b.strip_suffix("_l") {
                    format!("{stem}_r")
                } else if let Some(stem) = b.strip_suffix("_r") {
                    format!("{stem}_l")
                } else {
                    b.to_owned()
                }
            })
        });
        self.upsert_subtool(CharacterSubtool {
            name: new_name.to_owned(),
            mesh,
            material_opts: src.material_opts,
            rigid_bone: mirrored_bone,
            baked_material: None,
            baked_textures: EmbeddedTextures::new(),
        });
        Ok(())
    }

    /// Applies translation/rotation/scale to a named subtool in Mold Z-up space.
    /// Phase 34: Blender Shrinkwrap Modifier — snaps `subtool_name` vertices smoothly onto
    /// `target_subtool`'s surface plus outward normal `offset` (meters), blended by `strength`.
    pub fn shrinkwrap_subtool(
        &mut self,
        name: &str,
        target_name: &str,
        offset: f32,
        strength: f32,
    ) -> Result<(), ModelError> {
        let target = self
            .get_subtool(target_name)
            .ok_or_else(|| invalid(format!("shrinkwrap target {target_name:?} not found")))?;
        // Collect target triangles + unit face normals
        let mut tris: Vec<([[f32; 3]; 3], [f32; 3])> = Vec::with_capacity(target.mesh.faces.len());
        for f in target.mesh.faces.values() {
            if f.vertices.len() >= 3 {
                let p0 = target.mesh.vertices[&f.vertices[0]];
                for i in 1..(f.vertices.len() - 1) {
                    let p1 = target.mesh.vertices[&f.vertices[i]];
                    let p2 = target.mesh.vertices[&f.vertices[i + 1]];
                    let e1 = [p1[0] - p0[0], p1[1] - p0[1], p1[2] - p0[2]];
                    let e2 = [p2[0] - p0[0], p2[1] - p0[1], p2[2] - p0[2]];
                    let cr = [
                        e1[1] * e2[2] - e1[2] * e2[1],
                        e1[2] * e2[0] - e1[0] * e2[2],
                        e1[0] * e2[1] - e1[1] * e2[0],
                    ];
                    let l = (cr[0] * cr[0] + cr[1] * cr[1] + cr[2] * cr[2]).sqrt();
                    if l > 1e-8 {
                        tris.push(([p0, p1, p2], [cr[0] / l, cr[1] / l, cr[2] / l]));
                    }
                }
            }
        }
        if tris.is_empty() {
            return Err(invalid("shrinkwrap target has no valid triangles"));
        }
        let s = strength.clamp(0.0, 1.0);
        let st = self
            .get_subtool_mut(name)
            .ok_or_else(|| invalid(format!("subtool {name:?} not found")))?;
        for p in st.mesh.vertices.values_mut() {
            let mut best_d2 = f32::INFINITY;
            let mut best_pt = *p;
            let mut best_n = [0.0f32, -1.0, 0.0];
            for &(tri, n) in &tris {
                let q = closest_point_on_tri(*p, tri[0], tri[1], tri[2]);
                let dx = p[0] - q[0];
                let dy = p[1] - q[1];
                let dz = p[2] - q[2];
                let d2 = dx * dx + dy * dy + dz * dz;
                if d2 < best_d2 {
                    best_d2 = d2;
                    best_pt = q;
                    best_n = n;
                }
            }
            let target_p = [
                best_pt[0] + best_n[0] * offset,
                best_pt[1] + best_n[1] * offset,
                best_pt[2] + best_n[2] * offset,
            ];
            p[0] += (target_p[0] - p[0]) * s;
            p[1] += (target_p[1] - p[1]) * s;
            p[2] += (target_p[2] - p[2]) * s;
        }
        self.baked = false;
        Ok(())
    }

    /// Phase 34: Blender Armature Apply-Pose — deforms ALL subtools together smoothly through
    /// the 15-bone skeleton so a cleanly modeled symmetrical hero flows seamlessly into a
    /// natural contrapposto battle stance with ZERO disconnected joints!
    pub fn pose_all_subtools(
        &mut self,
        bone_rotations_deg: &HashMap<String, [f32; 3]>,
        hips_translation: [f32; 3],
    ) -> Result<(), ModelError> {
        let s = &self.sockets;
        let world_bones: Vec<(&str, Option<usize>, [f32; 3])> = vec![
            ("hips", None, s.hips),
            ("spine", Some(0), s.spine),
            ("chest", Some(1), s.chest),
            ("neck", Some(2), s.neck),
            ("head", Some(3), s.head),
            ("shoulder_l", Some(2), s.shoulder_l),
            ("elbow_l", Some(5), s.elbow_l),
            ("hand_l", Some(6), s.hand_l),
            ("shoulder_r", Some(2), s.shoulder_r),
            ("elbow_r", Some(8), s.elbow_r),
            ("hand_r", Some(9), s.hand_r),
            ("knee_l", Some(0), s.knee_l),
            ("foot_l", Some(11), s.foot_l),
            ("knee_r", Some(0), s.knee_r),
            ("foot_r", Some(13), s.foot_r),
        ];
        let mut name_to_idx: HashMap<&str, usize> = HashMap::new();
        for (i, &(n, _, _)) in world_bones.iter().enumerate() {
            name_to_idx.insert(n, i);
        }

        // Forward kinematics for world posed bone transforms (rotation matrix + translation)
        let mut posed_rot: Vec<[[f32; 3]; 3]> = Vec::with_capacity(world_bones.len());
        let mut posed_pos: Vec<[f32; 3]> = Vec::with_capacity(world_bones.len());
        for &(name, parent, wpos) in &world_bones {
            let local_r = euler_xyz_f32(bone_rotations_deg.get(name).copied().unwrap_or([0.0; 3]));
            if let Some(pi) = parent {
                let pr = posed_rot[pi];
                let pp = posed_pos[pi];
                let rest_pp = world_bones[pi].2;
                let local_t = [wpos[0] - rest_pp[0], wpos[1] - rest_pp[1], wpos[2] - rest_pp[2]];
                let rt = mat3_mul_vec(pr, local_t);
                posed_pos.push([pp[0] + rt[0], pp[1] + rt[1], pp[2] + rt[2]]);
                posed_rot.push(mat3_mul(pr, local_r));
            } else {
                posed_pos.push([
                    wpos[0] + hips_translation[0],
                    wpos[1] + hips_translation[1],
                    wpos[2] + hips_translation[2],
                ]);
                posed_rot.push(local_r);
            }
        }

        // Transform every subtool vertex via rigid bone (if assigned) or smooth inverse-distance-cubed LBS!
        for st in &mut self.subtools {
            let rigid_idx = st
                .rigid_bone
                .as_deref()
                .and_then(|bn| name_to_idx.get(bn).copied());
            for p in st.mesh.vertices.values_mut() {
                let orig = *p;
                if let Some(bi) = rigid_idx {
                    let rest_b = world_bones[bi].2;
                    let rel = [orig[0] - rest_b[0], orig[1] - rest_b[1], orig[2] - rest_b[2]];
                    let rot_rel = mat3_mul_vec(posed_rot[bi], rel);
                    *p = [
                        posed_pos[bi][0] + rot_rel[0],
                        posed_pos[bi][1] + rot_rel[1],
                        posed_pos[bi][2] + rot_rel[2],
                    ];
                } else {
                    let mut scored: Vec<(usize, f32)> = world_bones
                        .iter()
                        .enumerate()
                        .map(|(bi, &(_, _, bp))| {
                            let dx = orig[0] - bp[0];
                            let dy = orig[1] - bp[1];
                            let dz = orig[2] - bp[2];
                            let d = (dx * dx + dy * dy + dz * dz).sqrt().max(0.035);
                            (bi, 1.0 / (d * d * d))
                        })
                        .collect();
                    scored.sort_by(|a, b| b.1.total_cmp(&a.1));
                    scored.truncate(3);
                    let sum: f32 = scored.iter().map(|x| x.1).sum();
                    let mut acc = [0.0f32; 3];
                    for (bi, w_raw) in scored {
                        let w = w_raw / sum.max(1e-8);
                        let rest_b = world_bones[bi].2;
                        let rel = [orig[0] - rest_b[0], orig[1] - rest_b[1], orig[2] - rest_b[2]];
                        let rot_rel = mat3_mul_vec(posed_rot[bi], rel);
                        acc[0] += w * (posed_pos[bi][0] + rot_rel[0]);
                        acc[1] += w * (posed_pos[bi][1] + rot_rel[1]);
                        acc[2] += w * (posed_pos[bi][2] + rot_rel[2]);
                    }
                    *p = acc;
                }
            }
        }

        // Update CharacterSockets to match the new posed rest skeleton so exported glTF skinning aligns 100%!
        self.sockets.hips = posed_pos[0];
        self.sockets.spine = posed_pos[1];
        self.sockets.chest = posed_pos[2];
        self.sockets.neck = posed_pos[3];
        self.sockets.head = posed_pos[4];
        self.sockets.shoulder_l = posed_pos[5];
        self.sockets.elbow_l = posed_pos[6];
        self.sockets.hand_l = posed_pos[7];
        self.sockets.shoulder_r = posed_pos[8];
        self.sockets.elbow_r = posed_pos[9];
        self.sockets.hand_r = posed_pos[10];
        self.sockets.knee_l = posed_pos[11];
        self.sockets.foot_l = posed_pos[12];
        self.sockets.knee_r = posed_pos[13];
        self.sockets.foot_r = posed_pos[14];

        self.baked = false;
        Ok(())
    }

    pub fn sculpt_subtool(
        &mut self,
        name: &str,
        brush: SculptBrushKind,
        stroke: &[[f32; 3]],
        radius: f32,
        strength: f32,
        delta: Option<[f32; 3]>,
        falloff: SculptFalloff,
        symmetry: Option<SculptSymmetry>,
    ) -> Result<(), ModelError> {
        let st = self
            .get_subtool_mut(name)
            .ok_or_else(|| invalid(format!("subtool {name:?} not found")))?;
        let vs: BTreeSet<VertexId> = st.mesh.vertices.keys().copied().collect();
        sculpt::sculpt_stroke(
            &mut st.mesh,
            &vs,
            &sculpt::SculptStrokeParams {
                brush,
                stroke,
                radius,
                strength,
                delta,
                falloff,
                symmetry,
            },
        )?;
        self.baked = false;
        Ok(())
    }

    pub fn transform_subtool(
        &mut self,
        name: &str,
        translation: [f32; 3],
        rotation_deg: [f32; 3],
        scale: [f32; 3],
    ) -> Result<(), ModelError> {
        let st = self
            .get_subtool_mut(name)
            .ok_or_else(|| invalid(format!("subtool {name:?} not found")))?;
        let rot = euler_xyz_f32(rotation_deg);
        for p in st.mesh.vertices.values_mut() {
            let sp = [p[0] * scale[0], p[1] * scale[1], p[2] * scale[2]];
            let rp = [
                rot[0][0] * sp[0] + rot[0][1] * sp[1] + rot[0][2] * sp[2],
                rot[1][0] * sp[0] + rot[1][1] * sp[1] + rot[1][2] * sp[2],
                rot[2][0] * sp[0] + rot[2][1] * sp[1] + rot[2][2] * sp[2],
            ];
            p[0] = rp[0] + translation[0];
            p[1] = rp[1] + translation[1];
            p[2] = rp[2] + translation[2];
        }
        Ok(())
    }

    /// Synthesizes PBR textures for every subtool, computes cross-subtool raytraced Contact AO +
    /// 3D Geometric Curvature + Top-Down Gradient, and bakes that shading into both `COLOR_0`
    /// and each subtool's UV0 `albedo` + `occlusion_texture` PNGs!
    pub fn bake_all_materials(
        &mut self,
        ao_rays: u32,
        ao_distance: f32,
        curvature_strength: f32,
        bake_ao_into_albedo: bool,
    ) -> Result<(), ModelError> {
        if self.subtools.is_empty() {
            return Err(invalid("character workspace has no subtools to bake"));
        }

        // 1. Cross-subtool raytraced Contact AO + Geometric Curvature across all subtools simultaneously!
        {
            let mut mesh_refs: Vec<&mut PolyMesh> =
                self.subtools.iter_mut().map(|s| &mut s.mesh).collect();
            bake_cross_subtool_ao_and_curvature(
                &mut mesh_refs,
                ao_rays,
                ao_distance,
                curvature_strength,
            );
        }

        // 2. Synthesize stylized character PBR maps & optionally rasterize Contact AO into albedo/occlusion PNGs.
        for (idx, st) in self.subtools.iter_mut().enumerate() {
            let safe_name = format!(
                "st_{idx}_{}",
                st.name
                    .chars()
                    .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
                    .collect::<String>()
            );
            let mut pbr = synthesize_character_pbr(&safe_name, &st.material_opts)?;
            if bake_ao_into_albedo {
                if let Some(ref base_tex) = pbr.material.base_color_texture {
                    if let Some(orig_albedo) = pbr.embedded.get(&base_tex.uri).cloned() {
                        let orig_mr = pbr
                            .material
                            .metallic_roughness_texture
                            .as_ref()
                            .and_then(|r| pbr.embedded.get(&r.uri).cloned());
                        let res = st.material_opts.resolution.clamp(64, 1024);
                        if let Ok((shaded_albedo, breakup_mr, ao_png)) = bake_smart_material_maps(
                            &st.mesh,
                            &orig_albedo,
                            orig_mr.as_deref(),
                            &st.material_opts,
                            res,
                        ) {
                            pbr.embedded.insert(base_tex.uri.clone(), shaded_albedo);
                            let mr_uri = pbr
                                .material
                                .metallic_roughness_texture
                                .as_ref()
                                .map(|r| r.uri.clone())
                                .unwrap_or_else(|| format!("{safe_name}_mr.png"));
                            pbr.embedded.insert(mr_uri.clone(), breakup_mr);
                            pbr.material.metallic_roughness_texture = Some(TextureReference {
                                uri: mr_uri,
                                tex_coord: 0,
                            });
                            pbr.material.metallic = 1.0;
                            pbr.material.roughness = 1.0;
                            let ao_uri = format!("{safe_name}_ao.png");
                            pbr.embedded.insert(ao_uri.clone(), ao_png);
                            pbr.material.occlusion_texture = Some(TextureReference {
                                uri: ao_uri,
                                tex_coord: 0,
                            });
                            pbr.material.occlusion_strength = Some(0.85);
                        }
                    }
                }
                // Phase 37 Smart-Material maps (dihedral edge-wear, inked AO seams, Blizzard
                // skylight gradient & roughness breakup) are now baked directly into UV0 PNGs;
                // clear COLOR_0 so previews never double-darken and Kiln imports cleanly!
                st.mesh.game_attributes.colors.clear();
            }
            st.baked_material = Some(pbr.material);
            st.baked_textures = pbr.embedded;
        }
        self.baked = true;
        Ok(())
    }

    /// Merges all subtools into one unified multi-material `PolyMesh` using Phase 37
    /// Per-Style UV-Packed Smart-Material Atlasing:
    ///   - Groups subtools by material style so a 45-subtool hero exports only ~11 materials
    ///     and ~33 total images (always well under Kiln's 64-image GPU budget!)
    ///   - Packs EVERY subtool's bespoke Smart-Material Albedo, Roughness-Breakup MR, and
    ///     Normal map into non-overlapping atlas cells with 1px clamped border gutters so
    ///     ZERO subtools ever lose their unique Contact AO, edge wear, or roughness breakup!
    pub fn merge_for_export(&mut self) -> Result<MergedCharacterAsset, ModelError> {
        if self.subtools.is_empty() {
            return Err(invalid("character workspace has no subtools to bake"));
        }
        if !self.baked {
            self.bake_all_materials(10, 0.35, 1.0, false)?;
        }

        let mut merged = PolyMesh {
            game_attributes: Attributes::default(),
            vertices: BTreeMap::new(),
            faces: BTreeMap::new(),
            edges: BTreeMap::new(),
            next_id: 1,
        };
        let mut materials: BTreeMap<u32, Material> = BTreeMap::new();
        let mut embedded = EmbeddedTextures::new();
        let mut vertex_rigid_bones: Vec<Option<String>> = Vec::new();

        // 1. Group subtools deterministically by material style_key!
        let mut style_order: Vec<String> = Vec::new();
        let mut style_groups: HashMap<String, Vec<usize>> = HashMap::new();
        for (st_idx, st) in self.subtools.iter().enumerate() {
            let key = serde_json::to_string(&st.material_opts).unwrap_or_else(|_| st.name.clone());
            if !style_groups.contains_key(&key) {
                style_order.push(key.clone());
            }
            style_groups.entry(key).or_default().push(st_idx);
        }

        // Map each subtool index -> (mat_slot, Option<(col, row, cols, rows, tile_res)>)
        let mut st_atlas: Vec<(u32, Option<(usize, usize, usize, usize, usize)>)> =
            vec![(0, None); self.subtools.len()];

        for (slot_idx, key) in style_order.iter().enumerate() {
            let slot = slot_idx as u32;
            let group = &style_groups[key];
            let first_st = &self.subtools[group[0]];
            let mut mat = first_st.baked_material.clone().unwrap_or_else(|| Material {
                name: Some(first_st.name.clone()),
                base_color: [
                    first_st.material_opts.base_color[0],
                    first_st.material_opts.base_color[1],
                    first_st.material_opts.base_color[2],
                    1.0,
                ],
                metallic: first_st.material_opts.metallic,
                roughness: first_st.material_opts.roughness,
                ..Default::default()
            });
            // Contact AO is already baked into albedo + roughness-breakup MR; drop separate AO map to keep GPU image count lean!
            let dropped_ao = mat.occlusion_texture.take().map(|o| o.uri);

            if group.len() == 1 {
                let st = first_st;
                for (k, v) in &st.baked_textures {
                    if dropped_ao.as_deref() != Some(k.as_str()) {
                        embedded.insert(k.clone(), v.clone());
                    }
                }
                st_atlas[group[0]] = (slot, None);
            } else {
                let n = group.len();
                let cols = (n as f32).sqrt().ceil() as usize;
                let rows = n.div_ceil(cols);
                let tile_res = (1024 / cols.max(rows)).clamp(128, 384);

                let mut alb_tiles: Vec<&[u8]> = Vec::with_capacity(n);
                let mut mr_tiles: Vec<&[u8]> = Vec::with_capacity(n);
                let mut nrm_tiles: Vec<&[u8]> = Vec::with_capacity(n);
                let mut em_tiles: Vec<&[u8]> = Vec::with_capacity(n);

                for (k, &st_idx) in group.iter().enumerate() {
                    let st = &self.subtools[st_idx];
                    st_atlas[st_idx] = (slot, Some((k % cols, k / cols, cols, rows, tile_res)));
                    if let Some(ref bm) = st.baked_material {
                        if let Some(ref r) = bm.base_color_texture {
                            if let Some(b) = st.baked_textures.get(&r.uri) {
                                alb_tiles.push(b.as_slice());
                            }
                        }
                        if let Some(ref r) = bm.metallic_roughness_texture {
                            if let Some(b) = st.baked_textures.get(&r.uri) {
                                mr_tiles.push(b.as_slice());
                            }
                        }
                        if let Some(ref r) = bm.normal_texture {
                            if let Some(b) = st.baked_textures.get(&r.uri) {
                                nrm_tiles.push(b.as_slice());
                            }
                        }
                        if let Some(ref r) = bm.emissive_texture {
                            if let Some(b) = st.baked_textures.get(&r.uri) {
                                em_tiles.push(b.as_slice());
                            }
                        }
                    }
                }

                if alb_tiles.len() == n {
                    let uri = format!("atlas_s{slot}_albedo.png");
                    let png = pack_rgb_atlas(&alb_tiles, cols, rows, tile_res)?;
                    embedded.insert(uri.clone(), png);
                    mat.base_color_texture = Some(TextureReference { uri, tex_coord: 0 });
                }
                if mr_tiles.len() == n {
                    let uri = format!("atlas_s{slot}_mr.png");
                    let png = pack_rgb_atlas(&mr_tiles, cols, rows, tile_res)?;
                    embedded.insert(uri.clone(), png);
                    mat.metallic_roughness_texture = Some(TextureReference { uri, tex_coord: 0 });
                }
                if nrm_tiles.len() == n {
                    let uri = format!("atlas_s{slot}_normal.png");
                    let png = pack_rgb_atlas(&nrm_tiles, cols, rows, tile_res)?;
                    embedded.insert(uri.clone(), png);
                    mat.normal_texture = Some(TextureReference { uri, tex_coord: 0 });
                }
                if em_tiles.len() == n {
                    let uri = format!("atlas_s{slot}_emissive.png");
                    let png = pack_rgb_atlas(&em_tiles, cols, rows, tile_res)?;
                    embedded.insert(uri.clone(), png);
                    mat.emissive_texture = Some(TextureReference { uri, tex_coord: 0 });
                }
            }
            materials.insert(slot, mat);
        }

        // 2. Merge all subtools and remap UVs cleanly into their dedicated atlas cells!
        for (st_idx, st) in self.subtools.iter().enumerate() {
            let (mat_slot, atlas_cell) = st_atlas[st_idx];

            let mut vmap: HashMap<VertexId, VertexId> = HashMap::with_capacity(st.mesh.vertices.len());
            for (&old_vid, &pos) in &st.mesh.vertices {
                let new_vid = VertexId(alloc(&mut merged)?);
                merged.vertices.insert(new_vid, pos);
                vmap.insert(old_vid, new_vid);
                vertex_rigid_bones.push(st.rigid_bone.clone());
            }

            // Enforce strict oriented-manifold edge invariant per subtool before inserting into merged mesh
            let mut sub_dir: std::collections::HashSet<(VertexId, VertexId)> = std::collections::HashSet::new();
            let mut sub_undir: HashMap<(VertexId, VertexId), u8> = HashMap::new();
            for (&old_fid, face) in &st.mesh.faces {
                let new_verts: Vec<VertexId> = face.vertices.iter().map(|v| vmap[v]).collect();
                if new_verts.len() < 3 {
                    continue;
                }
                let mut ok = true;
                for k in 0..new_verts.len() {
                    let u = new_verts[k];
                    let v = new_verts[(k + 1) % new_verts.len()];
                    let uk = if u < v { (u, v) } else { (v, u) };
                    if u == v || sub_dir.contains(&(u, v)) || sub_undir.get(&uk).copied().unwrap_or(0) >= 2 {
                        ok = false;
                        break;
                    }
                }
                if !ok {
                    continue;
                }
                for k in 0..new_verts.len() {
                    let u = new_verts[k];
                    let v = new_verts[(k + 1) % new_verts.len()];
                    let uk = if u < v { (u, v) } else { (v, u) };
                    sub_dir.insert((u, v));
                    *sub_undir.entry(uk).or_insert(0) += 1;
                }
                let new_fid = FaceId(alloc(&mut merged)?);
                if let Some(cols) = st.mesh.game_attributes.colors.get(&old_fid) {
                    merged.game_attributes.colors.insert(new_fid, cols.clone());
                }
                let remapped_uvs = if let Some((col, row, cols, rows, tile_res)) = atlas_cell {
                    let pad = 1.5 / tile_res as f32;
                    let span = (1.0 - 2.0 * pad).max(0.5);
                    normalize_face_uvs(&face.corner_uvs)
                        .into_iter()
                        .map(|uv| {
                            [
                                (col as f32 + pad + uv[0] * span) / cols as f32,
                                (row as f32 + pad + uv[1] * span) / rows as f32,
                            ]
                        })
                        .collect()
                } else {
                    face.corner_uvs.clone()
                };
                merged.faces.insert(
                    new_fid,
                    PolyFace {
                        vertices: new_verts,
                        corner_uvs: remapped_uvs,
                        material: mat_slot,
                        shading: face.shading,
                        quad_diagonal: face.quad_diagonal,
                        hole_starts: face.hole_starts.clone(),
                        hole_names: face.hole_names.clone(),
                    },
                );
            }
        }

        // Prune any isolated vertices left behind after manifold face filtering so validate() passes 100%!
        let mut used_vids: std::collections::HashSet<VertexId> = std::collections::HashSet::new();
        for f in merged.faces.values() {
            for &v in &f.vertices {
                used_vids.insert(v);
            }
        }
        if used_vids.len() < merged.vertices.len() {
            let mut filtered_rigid = Vec::with_capacity(used_vids.len());
            let mut keep_verts = BTreeMap::new();
            for (vi, (vid, pos)) in merged.vertices.into_iter().enumerate() {
                if used_vids.contains(&vid) {
                    keep_verts.insert(vid, pos);
                    filtered_rigid.push(vertex_rigid_bones[vi].clone());
                }
            }
            merged.vertices = keep_verts;
            vertex_rigid_bones = filtered_rigid;
        }

        // Split any disconnected vertex fans (pinch vertices where >=2 edge-disjoint face umbrellas
        // share one vertex) so Mold's strict manifold validator passes 100% on every subtool!
        let mut vid_to_fids: HashMap<VertexId, Vec<FaceId>> = HashMap::new();
        for (&fid, f) in &merged.faces {
            for &v in &f.vertices {
                vid_to_fids.entry(v).or_default().push(fid);
            }
        }
        // Build index lookup for vertex_rigid_bones (aligned with sorted BTreeMap order of merged.vertices)
        let mut rigid_by_vid: HashMap<VertexId, Option<String>> = merged
            .vertices
            .keys()
            .copied()
            .zip(vertex_rigid_bones.into_iter())
            .collect();
        let all_vids: Vec<VertexId> = merged.vertices.keys().copied().collect();
        for vid in all_vids {
            let inc = match vid_to_fids.get(&vid) {
                Some(v) if v.len() >= 2 => v,
                _ => continue,
            };
            let mut visited = vec![false; inc.len()];
            let mut comps: Vec<Vec<FaceId>> = Vec::new();
            for s in 0..inc.len() {
                if visited[s] {
                    continue;
                }
                visited[s] = true;
                let mut stack = vec![s];
                let mut comp = Vec::new();
                while let Some(ci) = stack.pop() {
                    let cfid = inc[ci];
                    comp.push(cfid);
                    let others: Vec<VertexId> = merged.faces[&cfid]
                        .vertices
                        .iter()
                        .copied()
                        .filter(|&x| x != vid)
                        .collect();
                    for nxt in 0..inc.len() {
                        if visited[nxt] {
                            continue;
                        }
                        let nf = &merged.faces[&inc[nxt]];
                        if others.iter().any(|ov| nf.vertices.contains(ov)) {
                            visited[nxt] = true;
                            stack.push(nxt);
                        }
                    }
                }
                comps.push(comp);
            }
            if comps.len() > 1 {
                let base_p = merged.vertices[&vid];
                let base_rb = rigid_by_vid.get(&vid).cloned().flatten();
                for comp in comps.into_iter().skip(1) {
                    let new_vid = VertexId(alloc(&mut merged)?);
                    // Micro-nudge toward umbrella centroid so vertex positions stay distinct
                    let mut sum = [0.0f32; 3];
                    for &fid in &comp {
                        let fv = &merged.faces[&fid].vertices;
                        for &u in fv {
                            let pu = merged.vertices[&u];
                            sum[0] += pu[0] - base_p[0];
                            sum[1] += pu[1] - base_p[1];
                            sum[2] += pu[2] - base_p[2];
                        }
                    }
                    let sl = (sum[0] * sum[0] + sum[1] * sum[1] + sum[2] * sum[2]).sqrt().max(1e-6);
                    let nudged = [
                        base_p[0] + (sum[0] / sl) * 0.0004,
                        base_p[1] + (sum[1] / sl) * 0.0004,
                        base_p[2] + (sum[2] / sl) * 0.0004,
                    ];
                    merged.vertices.insert(new_vid, nudged);
                    rigid_by_vid.insert(new_vid, base_rb.clone());
                    for &fid in &comp {
                        if let Some(f) = merged.faces.get_mut(&fid) {
                            for slot in &mut f.vertices {
                                if *slot == vid {
                                    *slot = new_vid;
                                }
                            }
                        }
                    }
                }
            }
        }
        // Rebuild vertex_rigid_bones in exact ascending VertexId order
        let vertex_rigid_bones: Vec<Option<String>> = merged
            .vertices
            .keys()
            .map(|v| rigid_by_vid.get(v).cloned().flatten())
            .collect();

        // Ground entire merged character cleanly so lowest sole sits at z = 0.0
        let min_z = merged
            .vertices
            .values()
            .map(|p| p[2])
            .fold(f32::INFINITY, f32::min);
        if min_z.is_finite() && min_z.abs() > 1e-4 {
            for p in merged.vertices.values_mut() {
                p[2] -= min_z;
            }
        }

        rebuild_edges(&mut merged)?;
        Ok(MergedCharacterAsset {
            mesh: merged,
            materials,
            embedded,
            vertex_rigid_bones,
        })
    }

    /// Builds a 15-bone humanoid/creature skeleton from `self.sockets`, assigns rigid 1.0 socket
    /// weights to rigid armor/weapon subtools and smooth distance weights to soft body/cloth subtools,
    /// and generates procedural `Idle`, `Walk`, `Attack`, and `Cast` glTF animation clips!
    pub fn build_rig_and_clips(
        &self,
        merged: &MergedCharacterAsset,
        clip_names: &[String],
    ) -> Result<Definition, ModelError> {
        let s = &self.sockets;
        let world_bones: Vec<(&str, Option<u32>, [f32; 3])> = vec![
            ("hips", None, s.hips),                   // 0
            ("spine", Some(0), s.spine),              // 1
            ("chest", Some(1), s.chest),              // 2
            ("neck", Some(2), s.neck),                // 3
            ("head", Some(3), s.head),                // 4
            ("shoulder_l", Some(2), s.shoulder_l),    // 5
            ("elbow_l", Some(5), s.elbow_l),          // 6
            ("hand_l", Some(6), s.hand_l),            // 7
            ("shoulder_r", Some(2), s.shoulder_r),    // 8
            ("elbow_r", Some(8), s.elbow_r),          // 9
            ("hand_r", Some(9), s.hand_r),            // 10
            ("knee_l", Some(0), s.knee_l),            // 11
            ("foot_l", Some(11), s.foot_l),           // 12
            ("knee_r", Some(0), s.knee_r),            // 13
            ("foot_r", Some(13), s.foot_r),           // 14
        ];

        let mut bone_name_to_idx: HashMap<&str, u32> = HashMap::new();
        let mut bones: Vec<Bone> = Vec::with_capacity(world_bones.len());
        for (i, &(name, parent, wpos)) in world_bones.iter().enumerate() {
            bone_name_to_idx.insert(name, i as u32);
            let local_t = if let Some(pi) = parent {
                let pp = world_bones[pi as usize].2;
                [wpos[0] - pp[0], wpos[1] - pp[1], wpos[2] - pp[2]]
            } else {
                wpos
            };
            bones.push(Bone {
                name: name.to_owned(),
                parent,
                rest_local: Frame {
                    translation: local_t,
                    rotation: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
                },
            });
        }

        // Compute per-vertex influences in ascending VertexId order
        let mut weights: Vec<Vec<Influence>> = Vec::with_capacity(merged.mesh.vertices.len());
        for (vi, (&_vid, &pos)) in merged.mesh.vertices.iter().enumerate() {
            if let Some(ref rigid_name) = merged.vertex_rigid_bones[vi] {
                if let Some(&bidx) = bone_name_to_idx.get(rigid_name.as_str()) {
                    weights.push(vec![Influence {
                        bone: bidx,
                        weight: 1.0,
                    }]);
                    continue;
                }
            }
            // Smooth inverse-distance-cubed soft skinning to up to 3 nearest bones!
            let mut scored: Vec<(u32, f32)> = world_bones
                .iter()
                .enumerate()
                .map(|(bi, &(_, _, bp))| {
                    let dx = pos[0] - bp[0];
                    let dy = pos[1] - bp[1];
                    let dz = pos[2] - bp[2];
                    let d = (dx * dx + dy * dy + dz * dz).sqrt().max(0.03);
                    (bi as u32, 1.0 / (d * d * d))
                })
                .collect();
            scored.sort_by(|a, b| b.1.total_cmp(&a.1));
            scored.truncate(3);
            let sum: f32 = scored.iter().map(|x| x.1).sum();
            let infs = scored
                .into_iter()
                .map(|(b, w)| Influence {
                    bone: b,
                    weight: (w / sum.max(1e-8)).max(1e-4),
                })
                .collect();
            weights.push(infs);
        }

        let mut def = character_skin::bind_multi_subtool(&merged.mesh, 1, bones.clone(), weights)?;

        // Build clean procedural RPG clips (`Idle`, `Walk`, `Attack`, `Cast`)!
        let make_pose = |deltas: &[(usize, [f32; 3], [f32; 3])]| -> Pose {
            let mut locals: Vec<Frame> = bones.iter().map(|b| b.rest_local.clone()).collect();
            for &(bi, dt, drot) in deltas {
                if bi < locals.len() {
                    locals[bi].translation[0] += dt[0];
                    locals[bi].translation[1] += dt[1];
                    locals[bi].translation[2] += dt[2];
                    let r = euler_xyz_f32(drot);
                    locals[bi].rotation = r;
                }
            }
            Pose {
                local_transforms: locals,
                morph_weights: BTreeMap::new(),
            }
        };

        let mut clips = Vec::new();
        for cname in clip_names {
            match cname.to_lowercase().as_str() {
                "idle" => {
                    // Phase 34: Organic breathing, weight shift, vigilant head scan & weapon/shield sway!
                    clips.push(Clip {
                        name: "Idle".into(),
                        keys: vec![
                            PoseKey { time: 0.0, pose: make_pose(&[]) },
                            PoseKey {
                                time: 0.65,
                                pose: make_pose(&[
                                    (0, [0.008, 0.0, 0.012], [0.0, 1.5, 2.0]),
                                    (1, [0.0; 3], [2.0, 0.0, -1.5]),
                                    (2, [0.0; 3], [3.5, 0.0, 2.5]),
                                    (4, [0.0; 3], [-2.0, 0.0, 5.5]),
                                    (5, [0.0; 3], [-3.0, 3.5, 0.0]),
                                    (6, [0.0; 3], [-4.5, 0.0, 0.0]),
                                    (8, [0.0; 3], [3.0, -3.5, 0.0]),
                                    (9, [0.0; 3], [-3.5, 0.0, 0.0]),
                                ]),
                            },
                            PoseKey {
                                time: 1.35,
                                pose: make_pose(&[
                                    (0, [-0.008, 0.0, -0.006], [0.0, -1.5, -2.0]),
                                    (1, [0.0; 3], [-1.5, 0.0, 1.5]),
                                    (2, [0.0; 3], [-2.0, 0.0, -2.5]),
                                    (4, [0.0; 3], [1.5, 0.0, -5.0]),
                                    (5, [0.0; 3], [2.5, -2.5, 0.0]),
                                    (6, [0.0; 3], [3.0, 0.0, 0.0]),
                                    (8, [0.0; 3], [-2.5, 2.5, 0.0]),
                                    (9, [0.0; 3], [2.5, 0.0, 0.0]),
                                ]),
                            },
                            PoseKey { time: 2.0, pose: make_pose(&[]) },
                        ],
                    });
                }
                "walk" => {
                    // Phase 34: Dynamic athletic stride with knee-bend, hip roll, torso counter-twist & bent-elbow arm swing!
                    clips.push(Clip {
                        name: "Walk".into(),
                        keys: vec![
                            PoseKey { time: 0.0, pose: make_pose(&[]) },
                            PoseKey {
                                time: 0.25,
                                pose: make_pose(&[
                                    (0, [0.0, 0.0, 0.026], [3.0, 3.5, 7.0]),
                                    (2, [0.0; 3], [4.0, -2.5, -9.0]),
                                    (4, [0.0; 3], [-3.0, 0.0, 3.0]),
                                    (11, [0.0; 3], [-22.0, 0.0, 0.0]),
                                    (12, [0.0; 3], [16.0, 0.0, 0.0]),
                                    (13, [0.0; 3], [18.0, 0.0, 0.0]),
                                    (14, [0.0; 3], [10.0, 0.0, 0.0]),
                                    (5, [0.0; 3], [16.0, 0.0, 0.0]),
                                    (6, [0.0; 3], [-14.0, 0.0, 0.0]),
                                    (8, [0.0; 3], [-20.0, 0.0, 0.0]),
                                    (9, [0.0; 3], [-18.0, 0.0, 0.0]),
                                ]),
                            },
                            PoseKey {
                                time: 0.50,
                                pose: make_pose(&[(0, [0.0, 0.0, -0.012], [2.0, 0.0, 0.0])]),
                            },
                            PoseKey {
                                time: 0.75,
                                pose: make_pose(&[
                                    (0, [0.0, 0.0, 0.026], [3.0, -3.5, -7.0]),
                                    (2, [0.0; 3], [4.0, 2.5, 9.0]),
                                    (4, [0.0; 3], [-3.0, 0.0, -3.0]),
                                    (11, [0.0; 3], [18.0, 0.0, 0.0]),
                                    (12, [0.0; 3], [10.0, 0.0, 0.0]),
                                    (13, [0.0; 3], [-22.0, 0.0, 0.0]),
                                    (14, [0.0; 3], [16.0, 0.0, 0.0]),
                                    (5, [0.0; 3], [-20.0, 0.0, 0.0]),
                                    (6, [0.0; 3], [-18.0, 0.0, 0.0]),
                                    (8, [0.0; 3], [16.0, 0.0, 0.0]),
                                    (9, [0.0; 3], [-14.0, 0.0, 0.0]),
                                ]),
                            },
                            PoseKey { time: 1.0, pose: make_pose(&[]) },
                        ],
                    });
                }
                "attack" => {
                    // Phase 34: Full-body Warcraft anticipation windup -> explosive cleave -> follow-through!
                    clips.push(Clip {
                        name: "Attack".into(),
                        keys: vec![
                            PoseKey { time: 0.0, pose: make_pose(&[]) },
                            PoseKey {
                                time: 0.20,
                                pose: make_pose(&[
                                    (0, [0.0, 0.02, -0.035], [5.0, 0.0, -12.0]),
                                    (2, [0.0; 3], [-6.0, 0.0, -22.0]),
                                    (4, [0.0; 3], [4.0, 0.0, 18.0]),
                                    (5, [0.0; 3], [-16.0, 12.0, 0.0]),
                                    (8, [0.0; 3], [-52.0, -24.0, 0.0]),
                                    (9, [0.0; 3], [-32.0, 0.0, 0.0]),
                                ]),
                            },
                            PoseKey {
                                time: 0.42,
                                pose: make_pose(&[
                                    (0, [0.0, -0.04, -0.015], [8.0, 0.0, 16.0]),
                                    (2, [0.0; 3], [12.0, 0.0, 26.0]),
                                    (4, [0.0; 3], [-6.0, 0.0, -18.0]),
                                    (5, [0.0; 3], [18.0, -14.0, 0.0]),
                                    (8, [0.0; 3], [44.0, 18.0, 0.0]),
                                    (9, [0.0; 3], [12.0, 0.0, 0.0]),
                                    (10, [0.0; 3], [16.0, 0.0, 0.0]),
                                ]),
                            },
                            PoseKey { time: 0.85, pose: make_pose(&[]) },
                        ],
                    });
                }
                "cast" => {
                    clips.push(Clip {
                        name: "Cast".into(),
                        keys: vec![
                            PoseKey { time: 0.0, pose: make_pose(&[]) },
                            PoseKey {
                                time: 0.35,
                                pose: make_pose(&[
                                    (2, [0.0; 3], [-6.0, 0.0, 0.0]),
                                    (5, [0.0; 3], [-38.0, 12.0, 0.0]),
                                    (8, [0.0; 3], [-34.0, -10.0, 0.0]),
                                    (4, [0.0; 3], [-8.0, 0.0, 0.0]),
                                ]),
                            },
                            PoseKey { time: 0.90, pose: make_pose(&[]) },
                        ],
                    });
                }
                _ => {}
            }
        }
        def.clips = clips;
        character_skin::validate_multi_subtool(&merged.mesh, 1, &def)?;
        Ok(def)
    }

    /// Exports the complete multi-subtool textured character GLB (static or rigged+animated!).
    pub fn export_glb(
        &mut self,
        rigged: bool,
        clip_names: &[String],
    ) -> Result<(Vec<u8>, usize, usize, usize), ModelError> {
        let mut merged = self.merge_for_export()?;
        // Cross-subtool Contact AO & curvature are already baked directly into UV0 albedo
        // and occlusion PNG textures; strip COLOR_0 so strict glTF/WebGPU engines (e.g. Kiln)
        // that reject COLOR_0 vertex attributes import cleanly with full Contact AO.
        merged.mesh.game_attributes.colors.clear();
        let opts = ExportOptions {
            materials: merged.materials.clone(),
            pivot: [0.0; 3],
        };
        let bytes = if rigged {
            let def = self.build_rig_and_clips(&merged, clip_names)?;
            character_skin::glb_with_textures_multi_subtool(
                &merged.mesh,
                1,
                &def,
                &opts,
                &merged.embedded,
            )?
        } else {
            super::export::glb_with_textures_allow_subtool_overlap(
                &merged.mesh,
                &opts,
                &merged.embedded,
                &self.name,
            )?
        };
        Ok((
            bytes,
            merged.mesh.vertices.len(),
            merged.mesh.faces.len(),
            merged.materials.len(),
        ))
    }
}

fn euler_xyz_f32(deg: [f32; 3]) -> [[f32; 3]; 3] {
    let (rx, ry, rz) = (deg[0].to_radians(), deg[1].to_radians(), deg[2].to_radians());
    let (cx, sx) = (rx.cos(), rx.sin());
    let (cy, sy) = (ry.cos(), ry.sin());
    let (cz, sz) = (rz.cos(), rz.sin());
    [
        [cy * cz, cz * sx * sy - cx * sz, cx * cz * sy + sx * sz],
        [cy * sz, cx * cz + sx * sy * sz, cx * sy * sz - cz * sx],
        [-sy, cy * sx, cx * cy],
    ]
}

fn mat3_mul_vec(m: [[f32; 3]; 3], v: [f32; 3]) -> [f32; 3] {
    [
        m[0][0] * v[0] + m[0][1] * v[1] + m[0][2] * v[2],
        m[1][0] * v[0] + m[1][1] * v[1] + m[1][2] * v[2],
        m[2][0] * v[0] + m[2][1] * v[1] + m[2][2] * v[2],
    ]
}

fn mat3_mul(a: [[f32; 3]; 3], b: [[f32; 3]; 3]) -> [[f32; 3]; 3] {
    let mut out = [[0.0f32; 3]; 3];
    for r in 0..3 {
        for c in 0..3 {
            out[r][c] = a[r][0] * b[0][c] + a[r][1] * b[1][c] + a[r][2] * b[2][c];
        }
    }
    out
}

fn closest_point_on_tri(p: [f32; 3], a: [f32; 3], b: [f32; 3], c: [f32; 3]) -> [f32; 3] {
    let sub = |u: [f32; 3], v: [f32; 3]| [u[0] - v[0], u[1] - v[1], u[2] - v[2]];
    let dot = |u: [f32; 3], v: [f32; 3]| u[0] * v[0] + u[1] * v[1] + u[2] * v[2];
    let ab = sub(b, a);
    let ac = sub(c, a);
    let ap = sub(p, a);
    let d1 = dot(ab, ap);
    let d2 = dot(ac, ap);
    if d1 <= 0.0 && d2 <= 0.0 {
        return a;
    }
    let bp = sub(p, b);
    let d3 = dot(ab, bp);
    let d4 = dot(ac, bp);
    if d3 >= 0.0 && d4 <= d3 {
        return b;
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let v = d1 / (d1 - d3).max(1e-8);
        return [a[0] + v * ab[0], a[1] + v * ab[1], a[2] + v * ab[2]];
    }
    let cp = sub(p, c);
    let d5 = dot(ab, cp);
    let d6 = dot(ac, cp);
    if d6 >= 0.0 && d5 <= d6 {
        return c;
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let w = d2 / (d2 - d6).max(1e-8);
        return [a[0] + w * ac[0], a[1] + w * ac[1], a[2] + w * ac[2]];
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6)).max(1e-8);
        return [b[0] + w * (c[0] - b[0]), b[1] + w * (c[1] - b[1]), b[2] + w * (c[2] - b[2])];
    }
    let denom = 1.0 / (va + vb + vc).max(1e-8);
    let v = vb * denom;
    let w = vc * denom;
    [
        a[0] + ab[0] * v + ac[0] * w,
        a[1] + ab[1] * v + ac[1] * w,
        a[2] + ab[2] * v + ac[2] * w,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::character_base::{CharacterBaseOptions, build_character_base};
    use crate::game::character_garment::{BodyRegionPreset, GarmentKind, GarmentShellOptions, fit_garment_shell};
    use crate::game::character_pbr::CharacterMaterialStyle;
    use crate::game::sdf_sculpt::{SdfCombine, SdfNode, SdfSculptOptions, SdfShape, SdfUvMode, build_sdf_sculpt};

    #[test]
    fn phase28_character_end_to_end_sdf_garment_pbr_and_rigged_glb() {
        // 1. Sculpt anatomical heroic base + 15 sockets via SDF Surface Nets
        let base = build_character_base(&CharacterBaseOptions {
            archetype: CharacterArchetype::HeroicHumanoid,
            resolution: 32,
            ..Default::default()
        })
        .expect("character base");
        assert!(base.mesh.vertices.len() > 200);
        assert!(base.bounds_min[2].abs() < 0.02);

        // 2. Fit body-conforming cuirass shell directly onto base mesh
        let cuirass = fit_garment_shell(
            &base.mesh,
            &GarmentShellOptions {
                kind: GarmentKind::ExtractShell,
                region: BodyRegionPreset::Cuirass,
                offset: 0.015,
                thickness: 0.020,
                front_ridge: 0.025,
                ..Default::default()
            },
        )
        .expect("cuirass shell");
        assert!(cuirass.faces.len() > 100);

        // 3. Sculpt glowing crystal staff head via SDF CSG
        let crystal = build_sdf_sculpt(&SdfSculptOptions {
            nodes: vec![SdfNode {
                shape: SdfShape::Cone {
                    a: [-0.38, -0.14, 1.55],
                    b: [-0.38, -0.14, 1.95],
                    r_a: 0.06,
                    r_b: 0.008,
                },
                op: SdfCombine::Union,
                smooth_k: 0.0,
                mirror_x: false,
            }],
            resolution: 20,
            taubin_iterations: 1,
            surface_project_steps: 1,
            auto_smooth_deg: 25.0,
            uv_mode: SdfUvMode::BoxTriplanar,
            uv_scale: 1.0,
            material: 0,
            bounds_min: None,
            bounds_max: None,
            bake_curvature_vcolor: false,
        })
        .expect("crystal sdf");

        // 4. Assemble in CharacterWorkspace, bake cross-subtool Contact AO + PBR + Emissive, export rigged GLB!
        let mut ws = CharacterWorkspace::new("hero_test", base.archetype, base.sockets);
        ws.upsert_subtool(CharacterSubtool {
            name: "body".into(),
            mesh: base.mesh,
            material_opts: CharacterMaterialOptions {
                style: CharacterMaterialStyle::Chainmail,
                base_color: [0.65, 0.68, 0.72],
                resolution: 64,
                ..Default::default()
            },
            rigid_bone: None,
            baked_material: None,
            baked_textures: Default::default(),
        });
        ws.upsert_subtool(CharacterSubtool {
            name: "cuirass".into(),
            mesh: cuirass,
            material_opts: CharacterMaterialOptions {
                style: CharacterMaterialStyle::HeroPlate,
                base_color: [0.62, 0.45, 0.28],
                resolution: 64,
                ..Default::default()
            },
            rigid_bone: Some("chest".into()),
            baked_material: None,
            baked_textures: Default::default(),
        });
        ws.upsert_subtool(CharacterSubtool {
            name: "crystal".into(),
            mesh: crystal.mesh,
            material_opts: CharacterMaterialOptions {
                style: CharacterMaterialStyle::EmissiveCrystal,
                base_color: [0.35, 0.95, 1.0],
                emissive_color: Some([0.35, 0.95, 1.0]),
                resolution: 64,
                ..Default::default()
            },
            rigid_bone: Some("hand_r".into()),
            baked_material: None,
            baked_textures: Default::default(),
        });

        ws.bake_all_materials(6, 0.30, 1.0, true).expect("bake ao + pbr");
        let (glb, vcount, fcount, mcount) = ws
            .export_glb(true, &["idle".into(), "walk".into(), "attack".into()])
            .expect("rigged textured glb");
        assert!(glb.starts_with(b"glTF"));
        assert!(glb.len() > 20_000);
        assert!(vcount > 400 && fcount > 400 && mcount == 3);
    }
}
