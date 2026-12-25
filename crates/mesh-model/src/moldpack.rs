//! Zero-parse little-endian `MOLDPAK1` binary asset & scene container format.
//!
//! The standalone container types and binary reader/writer live in [`mold_runtime`] and are
//! re-exported here; this module retains the [`pack_asset_from_mesh`] authoring bridge for
//! `PolyMesh` assets.

use crate::character_skin::{self, Clip, Definition, Pose};
use crate::game::export::Material;
use crate::{FaceId, ModelError, PolyMesh, invalid};
use std::collections::{BTreeMap, BTreeSet};

pub use mold_runtime::{
    ClipEvent, ClipEventKind, MOLDPAK_FLAG_CLIP_EVENTS, MOLDPAK_FLAG_COMPRESSED_TEXTURES,
    MOLDPAK_FLAG_EXTENDED_MATERIALS, MOLDPAK_FLAG_EXTENDED_SKIN, MOLDPAK_FLAG_INDEXED,
    MOLDPAK_FLAG_WORLD_PHYSICS_NAV, MOLDPAK_HEADER_BYTES, MOLDPAK_MAGIC, MOLDPAK_VERSION,
    MemoryPackSource, MoldPack, MoldPackHeader, MoldPackIndex, PackAsset, PackBone, PackCollider,
    PackCompressedTexture, PackEntryRef, PackMesh, PackMorphTarget, PackRagdollCapsule, PackScene,
    PackSceneInstance, PackSkin, PackSocket, PackSource, PackSubMesh, PackTexture,
    PackTextureFormat, WorldPhysicsNav,
};

fn validate_asset_name(name: &str) -> Result<(), ModelError> {
    if name.is_empty() || name.chars().count() > 128 || name.chars().any(char::is_control) {
        return Err(invalid(
            "asset name must be non-empty, <= 128 characters, and contain no control characters",
        ));
    }
    Ok(())
}

type PackVertexKey = ([u32; 3], [u32; 3], [u32; 2], [u32; 4], [u32; 4]);
type MorphSource = (Vec<[f32; 3]>, Vec<[[f32; 3]; 3]>);

fn evaluate_single_morph_corner_normals(
    ctx: &character_skin::DeformContext,
    def: &Definition,
    rest_tri_normal_lens: &[f64],
    target_name: &str,
    snapshot: &mut Option<PolyMesh>,
) -> Result<Vec<[[f32; 3]; 3]>, ModelError> {
    let unit_pose = Pose {
        morph_weights: BTreeMap::from([(target_name.to_owned(), 1.0)]),
        ..Pose::default()
    };
    let (positions, _) = ctx.deform_positions_only(def, &unit_pose)?;
    let triangles = &ctx.triangulation().mesh.triangles;
    let any_collapsed = triangles
        .iter()
        .zip(rest_tri_normal_lens)
        .any(|(tri, &rlen)| {
            let p0 = positions[tri[0] as usize].map(f64::from);
            let p1 = positions[tri[1] as usize].map(f64::from);
            let p2 = positions[tri[2] as usize].map(f64::from);
            let e1 = [p1[0] - p0[0], p1[1] - p0[1], p1[2] - p0[2]];
            let e2 = [p2[0] - p0[0], p2[1] - p0[1], p2[2] - p0[2]];
            let pn = crate::cross(e1, e2);
            let plen = crate::dot(pn, pn).sqrt();
            plen <= rlen * 1e-10
        });
    let scratch = snapshot.get_or_insert_with(|| ctx.clone_snapshot_template());
    if !any_collapsed {
        for ((_, dst), &pos) in scratch.vertices.iter_mut().zip(&positions) {
            *dst = pos;
        }
        if let Ok(ns) = crate::shading::corner_normals(scratch) {
            return Ok(ns);
        }
    }
    let (_, ns, _, _) = ctx.evaluate_pose_core_with_scratch(def, &unit_pose, true, scratch)?;
    Ok(ns)
}

#[allow(clippy::type_complexity)]
fn evaluate_morph_normals_from_ctx(
    ctx: &character_skin::DeformContext,
    def: &Definition,
) -> Result<Vec<Vec<[[f32; 3]; 3]>>, ModelError> {
    let morph_count = def.morph_targets.len();
    if morph_count == 0 {
        return Ok(Vec::new());
    }
    let rest_positions = ctx.rest_positions_f64();
    let rest_tri_normal_lens: Vec<f64> = ctx
        .triangulation()
        .mesh
        .triangles
        .iter()
        .map(|tri| {
            let p0 = rest_positions[tri[0] as usize];
            let p1 = rest_positions[tri[1] as usize];
            let p2 = rest_positions[tri[2] as usize];
            let e1 = [p1[0] - p0[0], p1[1] - p0[1], p1[2] - p0[2]];
            let e2 = [p2[0] - p0[0], p2[1] - p0[1], p2[2] - p0[2]];
            let rn = crate::cross(e1, e2);
            crate::dot(rn, rn).sqrt()
        })
        .collect();

    let workers = crate::spatial::cached_parallelism().min(morph_count);
    if workers <= 1 {
        let mut snapshot = None;
        let mut out = Vec::with_capacity(morph_count);
        for target in &def.morph_targets {
            out.push(evaluate_single_morph_corner_normals(
                ctx,
                def,
                &rest_tri_normal_lens,
                &target.name,
                &mut snapshot,
            )?);
        }
        return Ok(out);
    }

    let next_idx = std::sync::atomic::AtomicUsize::new(0);
    let rest_lens_ref = &rest_tri_normal_lens;
    let worker_results: Vec<Vec<(usize, Result<Vec<[[f32; 3]; 3]>, ModelError>)>> =
        std::thread::scope(|scope| {
            let next_ref = &next_idx;
            let mut handles = Vec::with_capacity(workers - 1);
            for _ in 1..workers {
                handles.push(scope.spawn(move || {
                    let mut local = Vec::new();
                    let mut snapshot = None;
                    loop {
                        let m = next_ref.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        if m >= morph_count {
                            break;
                        }
                        let res = evaluate_single_morph_corner_normals(
                            ctx,
                            def,
                            rest_lens_ref,
                            &def.morph_targets[m].name,
                            &mut snapshot,
                        );
                        local.push((m, res));
                    }
                    local
                }));
            }
            let mut main_local = Vec::new();
            let mut snapshot = None;
            loop {
                let m = next_ref.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                if m >= morph_count {
                    break;
                }
                let res = evaluate_single_morph_corner_normals(
                    ctx,
                    def,
                    rest_lens_ref,
                    &def.morph_targets[m].name,
                    &mut snapshot,
                );
                main_local.push((m, res));
            }
            let mut all = Vec::with_capacity(workers);
            all.push(main_local);
            for h in handles {
                all.push(h.join().expect("morph corner-normal worker panicked"));
            }
            all
        });

    let mut slots: Vec<Option<Result<Vec<[[f32; 3]; 3]>, ModelError>>> =
        (0..morph_count).map(|_| None).collect();
    for chunk in worker_results {
        for (m, res) in chunk {
            slots[m] = Some(res);
        }
    }
    let mut out = Vec::with_capacity(morph_count);
    for slot in slots {
        out.push(slot.expect("missing morph normal slot")?);
    }
    Ok(out)
}

/// Internal cross-crate helper for `mold::rig::build_skinned_engine_asset`:
/// computes triangulation + per-morph-target deformed corner normals in parallel
/// using a single `DeformContext` and per-worker scratch snapshots.
#[doc(hidden)]
#[allow(clippy::type_complexity)]
pub fn evaluate_morph_target_corner_normals(
    mesh: &PolyMesh,
    def: &Definition,
) -> Result<
    (
        Vec<[u32; 3]>,
        Vec<FaceId>,
        Vec<[f32; 3]>,
        Vec<Vec<[[f32; 3]; 3]>>,
    ),
    ModelError,
> {
    let ctx = character_skin::DeformContext::new(mesh, def.binding.source_revision, def)?;
    let morph_normals = evaluate_morph_normals_from_ctx(&ctx, def)?;
    let tri = ctx.triangulation();
    Ok((
        tri.mesh.triangles.clone(),
        tri.triangle_faces.clone(),
        tri.mesh.positions.clone(),
        morph_normals,
    ))
}

#[allow(clippy::too_many_arguments)]
fn build_pack_mesh_and_skin(
    name: String,
    lod_level: u32,
    mesh: &PolyMesh,
    slot_to_index: &BTreeMap<u32, u32>,
    max_distance_error: f32,
    max_normal_error_deg: f32,
    skin: Option<&Definition>,
) -> Result<(PackMesh, Option<PackSkin>), ModelError> {
    if mesh.faces.is_empty() || mesh.vertices.is_empty() {
        return Err(invalid("cannot build PackMesh from an empty mesh"));
    }
    crate::validate(mesh)?;

    struct SkinPrep {
        bones: Vec<PackBone>,
        packed_skin: Vec<([u16; 4], [f32; 4])>,
        dense_positions: Vec<Vec<[f32; 3]>>,
        clips: Vec<Clip>,
    }

    let skin_prep = if let Some(def) = skin {
        if def.weights.len() != mesh.vertices.len() {
            return Err(invalid(format!(
                "skin weight count ({}) does not match mesh vertex count ({})",
                def.weights.len(),
                mesh.vertices.len()
            )));
        }
        let inv_binds = character_skin::inverse_bind_matrices(def);
        if inv_binds.len() != def.bones.len() {
            return Err(invalid(format!(
                "inverse bind matrix count ({}) does not match bone count ({})",
                inv_binds.len(),
                def.bones.len()
            )));
        }

        let mut bones = Vec::with_capacity(def.bones.len());
        for (idx, (bone, inverse_bind_matrix)) in def.bones.iter().zip(inv_binds).enumerate() {
            let index =
                u32::try_from(idx).map_err(|_| invalid("skeleton bone index exceeds u32"))?;
            bones.push(PackBone {
                index,
                name: bone.name.clone(),
                parent: bone.parent,
                rest_translation: bone.rest_local.translation,
                rest_rotation: bone.rest_local.rotation,
                inverse_bind_matrix,
            });
        }

        let mut packed_skin = Vec::with_capacity(def.weights.len());
        for (v_idx, influences) in def.weights.iter().enumerate() {
            if influences.is_empty() || influences.len() > 4 {
                return Err(invalid(format!(
                    "vertex {v_idx} must have 1..=4 skin influences (got {})",
                    influences.len()
                )));
            }
            let mut j = [0u16; 4];
            let mut w = [0.0_f32; 4];
            for (slot, inf) in influences.iter().enumerate() {
                j[slot] = u16::try_from(inf.bone).map_err(|_| {
                    invalid(format!(
                        "vertex {v_idx} bone index {} exceeds u16 GPU joint limit",
                        inf.bone
                    ))
                })?;
                w[slot] = inf.weight;
            }
            packed_skin.push((j, w));
        }

        let v_count = mesh.vertices.len();
        let mut dense_positions = Vec::with_capacity(def.morph_targets.len());
        for target in &def.morph_targets {
            let mut dense_pos = vec![[0.0_f32; 3]; v_count];
            for delta in &target.deltas {
                let idx = delta.vertex as usize;
                if idx >= v_count {
                    return Err(invalid(format!(
                        "morph target '{}' vertex index {idx} out of bounds ({v_count})",
                        target.name
                    )));
                }
                dense_pos[idx] = delta.offset;
            }
            dense_positions.push(dense_pos);
        }

        Some(SkinPrep {
            bones,
            packed_skin,
            dense_positions,
            clips: def.clips.clone(),
        })
    } else {
        None
    };

    let has_morphs = skin.is_some_and(|def| !def.morph_targets.is_empty());
    let (normals, face_tris, tri_tangents, morph_normals_vec) = if has_morphs
        && crate::spatial::cached_parallelism() > 1
    {
        let def = skin.expect("skin present when has_morphs");
        let (nt_res, morph_res) = std::thread::scope(|scope| {
            let nt_handle = scope.spawn(|| {
                let (normals, face_tris) =
                    crate::shading::corner_normals_with_face_triangles(mesh)?;
                let tri_tangents =
                    crate::game::export::tangents_with_normals(mesh, &normals, &face_tris)?;
                Ok::<_, ModelError>((normals, face_tris, tri_tangents))
            });
            // Build DeformContext on the main thread so it hits thread-local `audit_reuse`.
            let morph_res =
                character_skin::DeformContext::new(mesh, def.binding.source_revision, def)
                    .and_then(|ctx| evaluate_morph_normals_from_ctx(&ctx, def));
            let nt_res = nt_handle
                .join()
                .expect("MOLDPAK1 normals/tangents worker panicked");
            (nt_res, morph_res)
        });
        let (normals, face_tris, tri_tangents) = nt_res?;
        let morph_normals = morph_res?;
        (normals, face_tris, tri_tangents, morph_normals)
    } else {
        let (normals, face_tris) = crate::shading::corner_normals_with_face_triangles(mesh)?;
        let tri_tangents = crate::game::export::tangents_with_normals(mesh, &normals, &face_tris)?;
        let morph_normals = if let Some(def) = skin
            && !def.morph_targets.is_empty()
        {
            let ctx = character_skin::DeformContext::new(mesh, def.binding.source_revision, def)?;
            evaluate_morph_normals_from_ctx(&ctx, def)?
        } else {
            Vec::new()
        };
        (normals, face_tris, tri_tangents, morph_normals)
    };

    let triangle_count = face_tris.len();

    let mut groups: BTreeMap<u32, Vec<(usize, FaceId, [usize; 3])>> = BTreeMap::new();
    let mut cached_slot: Option<(FaceId, u32)> = None;
    for (tri_idx, (face_id, corners)) in face_tris.into_iter().enumerate() {
        let slot = match cached_slot {
            Some((cid, s)) if cid == face_id => s,
            _ => {
                let s = mesh.faces[&face_id].material;
                cached_slot = Some((face_id, s));
                s
            }
        };
        groups
            .entry(slot)
            .or_default()
            .push((tri_idx, face_id, corners));
    }

    struct SkinBuilder {
        bones: Vec<PackBone>,
        packed_skin: Vec<([u16; 4], [f32; 4])>,
        joints: Vec<[u16; 4]>,
        weights: Vec<[f32; 4]>,
        morph_sources: Vec<MorphSource>,
        morph_targets: Vec<PackMorphTarget>,
        clips: Vec<Clip>,
    }

    let mut skin_builder = if let (Some(def), Some(prep)) = (skin, skin_prep) {
        let mut morph_sources: Vec<MorphSource> = Vec::with_capacity(def.morph_targets.len());
        let mut morph_targets: Vec<PackMorphTarget> = Vec::with_capacity(def.morph_targets.len());
        for ((target, dense_pos), morph_normals) in def
            .morph_targets
            .iter()
            .zip(prep.dense_positions)
            .zip(morph_normals_vec)
        {
            if morph_normals.len() != normals.len() {
                return Err(invalid(format!(
                    "morph target '{}' corner normal count ({}) does not match rest mesh ({})",
                    target.name,
                    morph_normals.len(),
                    normals.len()
                )));
            }
            morph_sources.push((dense_pos, morph_normals));
            morph_targets.push(PackMorphTarget {
                name: target.name.clone(),
                position_deltas: Vec::with_capacity(triangle_count * 2),
                normal_deltas: Vec::with_capacity(triangle_count * 2),
            });
        }

        Some(SkinBuilder {
            bones: prep.bones,
            packed_skin: prep.packed_skin,
            joints: Vec::with_capacity(triangle_count * 2),
            weights: Vec::with_capacity(triangle_count * 2),
            morph_sources,
            morph_targets,
            clips: prep.clips,
        })
    } else {
        None
    };

    let v_lookup = crate::fast_hash::VertexLookup::from_vertices(&mesh.vertices);
    let v_positions: Vec<[f32; 3]> = mesh.vertices.values().copied().collect();

    let has_colors = !mesh.game_attributes.colors.is_empty();
    let mut positions = Vec::with_capacity(triangle_count * 2);
    let mut out_normals = Vec::with_capacity(triangle_count * 2);
    let mut uvs = Vec::with_capacity(triangle_count * 2);
    let mut tangents = Vec::with_capacity(triangle_count * 2);
    let mut colors = if has_colors {
        Vec::with_capacity(triangle_count * 2)
    } else {
        Vec::new()
    };
    let mut indices = Vec::with_capacity(triangle_count * 3);
    let mut submeshes = Vec::with_capacity(groups.len());

    let mut min_b = [f32::INFINITY; 3];
    let mut max_b = [f32::NEG_INFINITY; 3];

    for (material_slot, tris) in groups {
        let material_index = *slot_to_index.get(&material_slot).ok_or_else(|| {
            invalid(format!(
                "missing deduplicated material slot {material_slot}"
            ))
        })?;
        let index_offset =
            u32::try_from(indices.len()).map_err(|_| invalid("mesh index count exceeds u32"))?;
        let mut vertex_map =
            crate::fast_hash::map_with_capacity::<PackVertexKey, u32>(tris.len() * 2);
        struct CachedPackFace<'a> {
            id: FaceId,
            face: &'a crate::PolyFace,
            colors: Option<&'a [[f32; 4]]>,
        }
        let mut cached_face: Option<CachedPackFace<'_>> = None;

        for (tri_idx, face_id, corners) in tris {
            let (face, face_colors) = match cached_face {
                Some(ref cf) if cf.id == face_id => (cf.face, cf.colors),
                _ => {
                    let face = &mesh.faces[&face_id];
                    let colors = if has_colors {
                        mesh.game_attributes.colors.get(&face_id).map(Vec::as_slice)
                    } else {
                        None
                    };
                    cached_face = Some(CachedPackFace {
                        id: face_id,
                        face,
                        colors,
                    });
                    (face, colors)
                }
            };
            for (k, corner) in corners.into_iter().enumerate() {
                let vid = face.vertices[corner];
                let v_ord = v_lookup.get(vid).expect("validated face vertex") as usize;
                let pos = v_positions[v_ord];
                let norm = normals[tri_idx][k];
                let uv = face.corner_uvs[corner];
                let tan = tri_tangents[tri_idx][k];
                let color = if has_colors {
                    face_colors.map_or([1.0_f32; 4], |v| v[corner])
                } else {
                    [0.0_f32; 4]
                };

                min_b = std::array::from_fn(|j| min_b[j].min(pos[j]));
                max_b = std::array::from_fn(|j| max_b[j].max(pos[j]));

                let key: PackVertexKey = (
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

                let vert_idx = if let Some(&existing) = vertex_map.get(&key) {
                    existing
                } else {
                    let next = u32::try_from(positions.len())
                        .map_err(|_| invalid("mesh vertex count exceeds u32"))?;
                    positions.push(pos);
                    out_normals.push(norm);
                    uvs.push(uv);
                    tangents.push(tan);
                    if has_colors {
                        colors.push(color);
                    }
                    if let Some(sb) = &mut skin_builder {
                        let (j, w) = sb.packed_skin[v_ord];
                        sb.joints.push(j);
                        sb.weights.push(w);
                        for ((dense_pos, morph_normals), dst) in
                            sb.morph_sources.iter().zip(sb.morph_targets.iter_mut())
                        {
                            dst.position_deltas.push(dense_pos[v_ord]);
                            let mn = morph_normals[tri_idx][k];
                            dst.normal_deltas.push([
                                mn[0] - norm[0],
                                mn[1] - norm[1],
                                mn[2] - norm[2],
                            ]);
                        }
                    }
                    vertex_map.insert(key, next);
                    next
                };
                indices.push(vert_idx);
            }
        }

        let end_index =
            u32::try_from(indices.len()).map_err(|_| invalid("mesh index count exceeds u32"))?;
        submeshes.push(PackSubMesh {
            material_index,
            material_slot,
            index_offset,
            index_count: end_index - index_offset,
        });
    }

    let pack_skin = skin_builder.map(|sb| PackSkin {
        bones: sb.bones,
        joints: sb.joints,
        weights: sb.weights,
        morph_targets: sb.morph_targets,
        clips: sb.clips,
        ragdoll_capsules: Vec::new(),
        sockets: Vec::new(),
    });

    Ok((
        PackMesh {
            name,
            lod_level,
            positions,
            normals: out_normals,
            uvs,
            tangents,
            colors,
            indices,
            submeshes,
            bounds: (min_b, max_b),
            max_distance_error,
            max_normal_error_deg,
        },
        pack_skin,
    ))
}

fn build_pack_collider(
    name: String,
    kind: String,
    mesh: &PolyMesh,
) -> Result<PackCollider, ModelError> {
    if mesh.faces.is_empty() || mesh.vertices.is_empty() {
        return Err(invalid("cannot build PackCollider from an empty mesh"));
    }
    crate::validate(mesh)?;
    let (normals, face_tris) = crate::shading::corner_normals_with_face_triangles(mesh)?;
    let tri_count = face_tris.len();

    let v_lookup = crate::fast_hash::VertexLookup::from_vertices(&mesh.vertices);
    let v_positions: Vec<[f32; 3]> = mesh.vertices.values().copied().collect();

    let mut positions = Vec::with_capacity(tri_count * 2);
    let mut out_normals = Vec::with_capacity(tri_count * 2);
    let mut indices = Vec::with_capacity(tri_count * 3);
    let mut min_b = [f32::INFINITY; 3];
    let mut max_b = [f32::NEG_INFINITY; 3];

    type ColKey = ([u32; 3], [u32; 3]);
    let mut vertex_map = crate::fast_hash::map_with_capacity::<ColKey, u32>(tri_count * 2);
    let mut cached_face: Option<(FaceId, &crate::PolyFace)> = None;

    for (tri_idx, (face_id, corners)) in face_tris.into_iter().enumerate() {
        let face = match cached_face {
            Some((cid, cf)) if cid == face_id => cf,
            _ => {
                let cf = &mesh.faces[&face_id];
                cached_face = Some((face_id, cf));
                cf
            }
        };
        for (k, corner) in corners.into_iter().enumerate() {
            let v_ord = v_lookup
                .get(face.vertices[corner])
                .expect("validated collider vertex") as usize;
            let pos = v_positions[v_ord];
            let norm = normals[tri_idx][k];
            min_b = std::array::from_fn(|j| min_b[j].min(pos[j]));
            max_b = std::array::from_fn(|j| max_b[j].max(pos[j]));
            let key: ColKey = (pos.map(f32::to_bits), norm.map(f32::to_bits));
            let vert_idx = if let Some(&existing) = vertex_map.get(&key) {
                existing
            } else {
                let next = u32::try_from(positions.len())
                    .map_err(|_| invalid("collider vertex count exceeds u32"))?;
                positions.push(pos);
                out_normals.push(norm);
                vertex_map.insert(key, next);
                next
            };
            indices.push(vert_idx);
        }
    }

    Ok(PackCollider {
        name,
        kind,
        positions,
        normals: out_normals,
        indices,
        bounds: (min_b, max_b),
    })
}

/// Build a complete GPU-ready [`PackAsset`] from validated source polygon meshes,
/// materials, embedded PNG textures, collision proxies, and optional skinning definition.
#[allow(clippy::too_many_arguments)]
pub fn pack_asset_from_mesh(
    name: &str,
    lod0: &PolyMesh,
    lods: &[(usize, PolyMesh, f32, f32)],
    colliders: &[(String, String, PolyMesh)],
    materials: &BTreeMap<u32, crate::game::export::Material>,
    embedded_textures: &crate::game::export::EmbeddedTextures,
    skin: Option<&crate::character_skin::Definition>,
) -> Result<PackAsset, ModelError> {
    crate::spatial::with_intersection_audit_reuse(|| {
        validate_asset_name(name)?;
        if lod0.faces.is_empty() || lod0.vertices.is_empty() {
            return Err(invalid("cannot pack an asset from an empty LOD0 mesh"));
        }

        let mut used_slots = BTreeSet::<u32>::new();
        for face in lod0.faces.values() {
            used_slots.insert(face.material);
        }
        for (_, lod_mesh, _, _) in lods {
            for face in lod_mesh.faces.values() {
                used_slots.insert(face.material);
            }
        }

        let mut out_materials = Vec::with_capacity(used_slots.len());
        let mut slot_to_index = BTreeMap::<u32, u32>::new();
        for slot in used_slots {
            let mat = materials.get(&slot).cloned().unwrap_or_else(|| Material {
                name: Some(format!("material_{slot}")),
                ..Default::default()
            });
            let index = u32::try_from(out_materials.len())
                .map_err(|_| invalid("material count exceeds u32"))?;
            out_materials.push(mat);
            slot_to_index.insert(slot, index);
        }

        let textures: Vec<PackTexture> = embedded_textures
            .iter()
            .map(|(uri, png_bytes)| PackTexture {
                uri: uri.clone(),
                png_bytes: png_bytes.clone(),
            })
            .collect();

        let (lod0_pack, pack_skin) = build_pack_mesh_and_skin(
            format!("{name}_LOD0"),
            0,
            lod0,
            &slot_to_index,
            0.0,
            0.0,
            skin,
        )?;

        let (extra_lods, pack_colliders) =
            if lods.len() + colliders.len() >= 2 && crate::spatial::cached_parallelism() > 1 {
                let slot_ref = &slot_to_index;
                let (lod_results, col_results) = std::thread::scope(|scope| {
                    let lod_handles: Vec<_> = lods
                        .iter()
                        .map(|(level, lod_mesh, max_dist_err, max_norm_err)| {
                            let level = *level;
                            let max_dist_err = *max_dist_err;
                            let max_norm_err = *max_norm_err;
                            let lod_name = format!("{name}_LOD{level}");
                            scope.spawn(move || {
                                let lod_level = u32::try_from(level)
                                    .map_err(|_| invalid("LOD level exceeds u32"))?;
                                let (pack_lod, _) = build_pack_mesh_and_skin(
                                    lod_name,
                                    lod_level,
                                    lod_mesh,
                                    slot_ref,
                                    max_dist_err,
                                    max_norm_err,
                                    None,
                                )?;
                                Ok::<_, ModelError>(pack_lod)
                            })
                        })
                        .collect();
                    let col_handles: Vec<_> = colliders
                        .iter()
                        .map(|(col_name, kind, col_mesh)| {
                            let col_name = col_name.clone();
                            let kind = kind.clone();
                            scope.spawn(move || build_pack_collider(col_name, kind, col_mesh))
                        })
                        .collect();
                    let lod_results: Vec<_> = lod_handles
                        .into_iter()
                        .map(|h| h.join().expect("MOLDPAK1 LOD worker panicked"))
                        .collect();
                    let col_results: Vec<_> = col_handles
                        .into_iter()
                        .map(|h| h.join().expect("MOLDPAK1 collider worker panicked"))
                        .collect();
                    (lod_results, col_results)
                });
                let mut extra_lods = Vec::with_capacity(lods.len());
                for res in lod_results {
                    extra_lods.push(res?);
                }
                let mut pack_colliders = Vec::with_capacity(colliders.len());
                for res in col_results {
                    pack_colliders.push(res?);
                }
                (extra_lods, pack_colliders)
            } else {
                let mut extra_lods = Vec::with_capacity(lods.len());
                for (level, lod_mesh, max_dist_err, max_norm_err) in lods {
                    let lod_level =
                        u32::try_from(*level).map_err(|_| invalid("LOD level exceeds u32"))?;
                    let (pack_lod, _) = build_pack_mesh_and_skin(
                        format!("{name}_LOD{level}"),
                        lod_level,
                        lod_mesh,
                        &slot_to_index,
                        *max_dist_err,
                        *max_norm_err,
                        None,
                    )?;
                    extra_lods.push(pack_lod);
                }

                let mut pack_colliders = Vec::with_capacity(colliders.len());
                for (col_name, kind, col_mesh) in colliders {
                    pack_colliders.push(build_pack_collider(
                        col_name.clone(),
                        kind.clone(),
                        col_mesh,
                    )?);
                }
                (extra_lods, pack_colliders)
            };

        let mut pack_lods = Vec::with_capacity(1 + extra_lods.len());
        pack_lods.push(lod0_pack);
        pack_lods.extend(extra_lods);

        Ok(PackAsset {
            name: name.to_owned(),
            materials: out_materials,
            textures,
            lods: pack_lods,
            colliders: pack_colliders,
            skin: pack_skin,
        })
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TextureChannelRole {
    AlbedoSrgb,
    LinearColor,
    NormalTangent,
    SingleChannelGray,
}

fn classify_texture_role(
    asset: &PackAsset,
    uri: &str,
    is_grayscale_png: bool,
) -> TextureChannelRole {
    let mut is_normal = false;
    let mut is_occlusion = false;
    let mut is_albedo_or_emissive = false;
    let mut is_metallic_roughness = false;
    for mat in &asset.materials {
        if mat.normal_texture.as_ref().is_some_and(|t| t.uri == uri) {
            is_normal = true;
        }
        if mat.occlusion_texture.as_ref().is_some_and(|t| t.uri == uri) {
            is_occlusion = true;
        }
        if mat
            .base_color_texture
            .as_ref()
            .is_some_and(|t| t.uri == uri)
            || mat.emissive_texture.as_ref().is_some_and(|t| t.uri == uri)
        {
            is_albedo_or_emissive = true;
        }
        if mat
            .metallic_roughness_texture
            .as_ref()
            .is_some_and(|t| t.uri == uri)
        {
            is_metallic_roughness = true;
        }
    }

    if is_normal {
        return TextureChannelRole::NormalTangent;
    }
    if is_albedo_or_emissive {
        return TextureChannelRole::AlbedoSrgb;
    }
    if is_occlusion && !is_metallic_roughness {
        return TextureChannelRole::SingleChannelGray;
    }
    if is_metallic_roughness {
        return TextureChannelRole::LinearColor;
    }

    let lower = uri.to_ascii_lowercase();
    if lower.contains("normal") || lower.contains("_nrm") {
        TextureChannelRole::NormalTangent
    } else if is_grayscale_png
        || lower.contains("ao")
        || lower.contains("occlusion")
        || lower.contains("roughness")
        || lower.contains("curvature")
        || lower.contains("height")
    {
        TextureChannelRole::SingleChannelGray
    } else if lower.contains("_mr") || lower.contains("metallic") {
        TextureChannelRole::LinearColor
    } else {
        TextureChannelRole::AlbedoSrgb
    }
}

fn decode_png_8bit(png_bytes: &[u8]) -> Result<(u32, u32, png::ColorType, Vec<u8>), ModelError> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(png_bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder
        .read_info()
        .map_err(|e| invalid(format!("failed to decode embedded PNG header: {e}")))?;
    let buf_size = reader
        .output_buffer_size()
        .ok_or_else(|| invalid("embedded PNG dimensions overflow output buffer size"))?;
    let mut buf = vec![0u8; buf_size];
    let info = reader
        .next_frame(&mut buf)
        .map_err(|e| invalid(format!("failed to decode embedded PNG pixels: {e}")))?;
    buf.truncate(info.buffer_size());
    Ok((info.width, info.height, info.color_type, buf))
}

fn pixels_to_rgba(
    color_type: png::ColorType,
    data: &[u8],
    pixel_count: usize,
) -> Result<Vec<u8>, ModelError> {
    let mut rgba = Vec::with_capacity(pixel_count * 4);
    match color_type {
        png::ColorType::Rgba => rgba.extend_from_slice(&data[..pixel_count * 4]),
        png::ColorType::Rgb => {
            for px in data[..pixel_count * 3].as_chunks::<3>().0 {
                rgba.extend_from_slice(&[px[0], px[1], px[2], 255]);
            }
        }
        png::ColorType::Grayscale => {
            for &g in &data[..pixel_count] {
                rgba.extend_from_slice(&[g, g, g, 255]);
            }
        }
        png::ColorType::GrayscaleAlpha => {
            for px in data[..pixel_count * 2].as_chunks::<2>().0 {
                rgba.extend_from_slice(&[px[0], px[0], px[0], px[1]]);
            }
        }
        other => {
            return Err(invalid(format!(
                "unsupported decoded PNG color type {other:?}"
            )));
        }
    }
    Ok(rgba)
}

fn pixels_to_rgb(
    color_type: png::ColorType,
    data: &[u8],
    pixel_count: usize,
) -> Result<Vec<u8>, ModelError> {
    let mut rgb = Vec::with_capacity(pixel_count * 3);
    match color_type {
        png::ColorType::Rgb => rgb.extend_from_slice(&data[..pixel_count * 3]),
        png::ColorType::Rgba => {
            for px in data[..pixel_count * 4].as_chunks::<4>().0 {
                rgb.extend_from_slice(&px[..3]);
            }
        }
        png::ColorType::Grayscale => {
            for &g in &data[..pixel_count] {
                rgb.extend_from_slice(&[g, g, g]);
            }
        }
        png::ColorType::GrayscaleAlpha => {
            for px in data[..pixel_count * 2].as_chunks::<2>().0 {
                let g = px[0];
                rgb.extend_from_slice(&[g, g, g]);
            }
        }
        other => {
            return Err(invalid(format!(
                "unsupported decoded PNG color type {other:?}"
            )));
        }
    }
    Ok(rgb)
}

fn pixels_to_rg(
    color_type: png::ColorType,
    data: &[u8],
    pixel_count: usize,
) -> Result<Vec<u8>, ModelError> {
    let mut rg = Vec::with_capacity(pixel_count * 2);
    match color_type {
        png::ColorType::Rgb => {
            for px in data[..pixel_count * 3].as_chunks::<3>().0 {
                rg.extend_from_slice(&[px[0], px[1]]);
            }
        }
        png::ColorType::Rgba => {
            for px in data[..pixel_count * 4].as_chunks::<4>().0 {
                rg.extend_from_slice(&[px[0], px[1]]);
            }
        }
        png::ColorType::Grayscale => {
            for &g in &data[..pixel_count] {
                rg.extend_from_slice(&[g, g]);
            }
        }
        png::ColorType::GrayscaleAlpha => {
            for px in data[..pixel_count * 2].as_chunks::<2>().0 {
                rg.extend_from_slice(&[px[0], px[1]]);
            }
        }
        other => {
            return Err(invalid(format!(
                "unsupported decoded PNG color type {other:?}"
            )));
        }
    }
    Ok(rg)
}

fn pixels_to_gray(
    color_type: png::ColorType,
    data: &[u8],
    pixel_count: usize,
) -> Result<Vec<u8>, ModelError> {
    let mut gray = Vec::with_capacity(pixel_count);
    match color_type {
        png::ColorType::Grayscale => gray.extend_from_slice(&data[..pixel_count]),
        png::ColorType::GrayscaleAlpha => {
            for px in data[..pixel_count * 2].as_chunks::<2>().0 {
                gray.push(px[0]);
            }
        }
        png::ColorType::Rgb => {
            for px in data[..pixel_count * 3].as_chunks::<3>().0 {
                gray.push(px[0]);
            }
        }
        png::ColorType::Rgba => {
            for px in data[..pixel_count * 4].as_chunks::<4>().0 {
                gray.push(px[0]);
            }
        }
        other => {
            return Err(invalid(format!(
                "unsupported decoded PNG color type {other:?}"
            )));
        }
    }
    Ok(gray)
}

/// Block-compress all embedded PNG textures across `pack.assets` into GPU-ready KTX2 containers
/// with full mipmap chains:
/// - Albedo / emissive maps → `Ktx2Bc1` (sRGB `VK_FORMAT_BC1_RGB_SRGB_BLOCK`)
/// - Linear metallic-roughness maps → `Ktx2Bc1` (linear `VK_FORMAT_BC1_RGB_UNORM_BLOCK`)
/// - Tangent-space normal maps → `Ktx2Bc5` (`VK_FORMAT_BC5_UNORM_BLOCK`)
/// - Ambient occlusion / roughness / single-channel maps → `Ktx2Bc4` (`VK_FORMAT_BC4_UNORM_BLOCK`)
pub fn compress_pack_textures_ktx2(
    pack: &MoldPack,
) -> Result<Vec<PackCompressedTexture>, ModelError> {
    use crate::game::texture_compress::{
        inspect_ktx2, write_ktx2_bc1, write_ktx2_bc4, write_ktx2_bc5, write_ktx2_bc7,
    };

    let has_variable_alpha = |color_type: png::ColorType, raw: &[u8], pixel_count: usize| -> bool {
        match color_type {
            png::ColorType::Rgba => raw
                .as_chunks::<4>()
                .0
                .iter()
                .take(pixel_count)
                .any(|px| px[3] < 255),
            png::ColorType::GrayscaleAlpha => raw
                .as_chunks::<2>()
                .0
                .iter()
                .take(pixel_count)
                .any(|px| px[1] < 255),
            _ => false,
        }
    };

    let mut out = Vec::new();
    for asset in &pack.assets {
        for tex in &asset.textures {
            let (width, height, color_type, raw) = decode_png_8bit(&tex.png_bytes)?;
            let pixel_count = (width as usize)
                .checked_mul(height as usize)
                .ok_or_else(|| invalid("PNG dimensions overflow pixel count"))?;
            let is_gray = matches!(
                color_type,
                png::ColorType::Grayscale | png::ColorType::GrayscaleAlpha
            );
            let variable_alpha = has_variable_alpha(color_type, &raw, pixel_count);
            let role = classify_texture_role(asset, &tex.uri, is_gray);
            let (format, ktx2_bytes) = match role {
                TextureChannelRole::AlbedoSrgb if variable_alpha => {
                    let rgba = pixels_to_rgba(color_type, &raw, pixel_count)?;
                    (
                        PackTextureFormat::Ktx2Bc7Srgb,
                        write_ktx2_bc7(width, height, &rgba, true, true)?,
                    )
                }
                TextureChannelRole::AlbedoSrgb => {
                    let rgb = pixels_to_rgb(color_type, &raw, pixel_count)?;
                    (
                        PackTextureFormat::Ktx2Bc1,
                        write_ktx2_bc1(width, height, &rgb, true, true)?,
                    )
                }
                TextureChannelRole::LinearColor if variable_alpha => {
                    let rgba = pixels_to_rgba(color_type, &raw, pixel_count)?;
                    (
                        PackTextureFormat::Ktx2Bc7Unorm,
                        write_ktx2_bc7(width, height, &rgba, true, false)?,
                    )
                }
                TextureChannelRole::LinearColor => {
                    let rgb = pixels_to_rgb(color_type, &raw, pixel_count)?;
                    (
                        PackTextureFormat::Ktx2Bc1,
                        write_ktx2_bc1(width, height, &rgb, true, false)?,
                    )
                }
                TextureChannelRole::NormalTangent => {
                    let rg = pixels_to_rg(color_type, &raw, pixel_count)?;
                    (
                        PackTextureFormat::Ktx2Bc5,
                        write_ktx2_bc5(width, height, &rg, true)?,
                    )
                }
                TextureChannelRole::SingleChannelGray => {
                    let gray = pixels_to_gray(color_type, &raw, pixel_count)?;
                    (
                        PackTextureFormat::Ktx2Bc4,
                        write_ktx2_bc4(width, height, &gray, true)?,
                    )
                }
            };
            let summary = inspect_ktx2(&ktx2_bytes)?;
            out.push(PackCompressedTexture {
                asset_name: asset.name.clone(),
                uri: tex.uri.clone(),
                format,
                width: summary.pixel_width,
                height: summary.pixel_height,
                mip_levels: summary.level_count,
                ktx2_bytes,
            });
        }
    }
    Ok(out)
}

/// Block-compress all embedded PNG textures across `pack.assets` into GPU-ready KTX2 containers
/// using BC7 for color maps (hero/high-quality albedo & linear color) and BC5/BC4 for normal/AO:
/// - Albedo / emissive maps → `Ktx2Bc7Srgb` (`VK_FORMAT_BC7_SRGB_BLOCK`)
/// - Linear metallic-roughness maps → `Ktx2Bc7Unorm` (`VK_FORMAT_BC7_UNORM_BLOCK`)
/// - Tangent-space normal maps → `Ktx2Bc5` (`VK_FORMAT_BC5_UNORM_BLOCK`)
/// - Ambient occlusion / roughness / single-channel maps → `Ktx2Bc4` (`VK_FORMAT_BC4_UNORM_BLOCK`)
pub fn compress_pack_textures_ktx2_bc7(
    pack: &MoldPack,
) -> Result<Vec<PackCompressedTexture>, ModelError> {
    use crate::game::texture_compress::{
        inspect_ktx2, write_ktx2_bc4, write_ktx2_bc5, write_ktx2_bc7,
    };

    let mut out = Vec::new();
    for asset in &pack.assets {
        for tex in &asset.textures {
            let (width, height, color_type, raw) = decode_png_8bit(&tex.png_bytes)?;
            let pixel_count = (width as usize)
                .checked_mul(height as usize)
                .ok_or_else(|| invalid("PNG dimensions overflow pixel count"))?;
            let is_gray = matches!(
                color_type,
                png::ColorType::Grayscale | png::ColorType::GrayscaleAlpha
            );
            let role = classify_texture_role(asset, &tex.uri, is_gray);
            let (format, ktx2_bytes) = match role {
                TextureChannelRole::AlbedoSrgb => {
                    let rgba = pixels_to_rgba(color_type, &raw, pixel_count)?;
                    (
                        PackTextureFormat::Ktx2Bc7Srgb,
                        write_ktx2_bc7(width, height, &rgba, true, true)?,
                    )
                }
                TextureChannelRole::LinearColor => {
                    let rgba = pixels_to_rgba(color_type, &raw, pixel_count)?;
                    (
                        PackTextureFormat::Ktx2Bc7Unorm,
                        write_ktx2_bc7(width, height, &rgba, true, false)?,
                    )
                }
                TextureChannelRole::NormalTangent => {
                    let rg = pixels_to_rg(color_type, &raw, pixel_count)?;
                    (
                        PackTextureFormat::Ktx2Bc5,
                        write_ktx2_bc5(width, height, &rg, true)?,
                    )
                }
                TextureChannelRole::SingleChannelGray => {
                    let gray = pixels_to_gray(color_type, &raw, pixel_count)?;
                    (
                        PackTextureFormat::Ktx2Bc4,
                        write_ktx2_bc4(width, height, &gray, true)?,
                    )
                }
            };
            let summary = inspect_ktx2(&ktx2_bytes)?;
            out.push(PackCompressedTexture {
                asset_name: asset.name.clone(),
                uri: tex.uri.clone(),
                format,
                width: summary.pixel_width,
                height: summary.pixel_height,
                mip_levels: summary.level_count,
                ktx2_bytes,
            });
        }
    }
    Ok(out)
}

/// Block-compress all embedded PNG textures across `pack.assets` into mobile/WebGL2-native KTX2
/// ETC2 RGB8 containers (`6×` VRAM compression vs RGBA8, 8 bytes per 4×4 block):
/// - Albedo / emissive maps → `Ktx2Etc2Srgb` (`VK_FORMAT_ETC2_R8G8B8_SRGB_BLOCK`)
/// - Linear metallic-roughness / normal / AO maps → `Ktx2Etc2Unorm` (`VK_FORMAT_ETC2_R8G8B8_UNORM_BLOCK`)
pub fn compress_pack_textures_ktx2_etc2(
    pack: &MoldPack,
) -> Result<Vec<PackCompressedTexture>, ModelError> {
    use crate::game::texture_compress::{inspect_ktx2, write_ktx2_etc2};

    let mut out = Vec::new();
    for asset in &pack.assets {
        for tex in &asset.textures {
            let (width, height, color_type, raw) = decode_png_8bit(&tex.png_bytes)?;
            let pixel_count = (width as usize)
                .checked_mul(height as usize)
                .ok_or_else(|| invalid("PNG dimensions overflow pixel count"))?;
            let is_gray = matches!(
                color_type,
                png::ColorType::Grayscale | png::ColorType::GrayscaleAlpha
            );
            let role = classify_texture_role(asset, &tex.uri, is_gray);
            let rgb = pixels_to_rgb(color_type, &raw, pixel_count)?;
            let (format, srgb) = match role {
                TextureChannelRole::AlbedoSrgb => (PackTextureFormat::Ktx2Etc2Srgb, true),
                TextureChannelRole::LinearColor
                | TextureChannelRole::NormalTangent
                | TextureChannelRole::SingleChannelGray => {
                    (PackTextureFormat::Ktx2Etc2Unorm, false)
                }
            };
            let ktx2_bytes = write_ktx2_etc2(width, height, &rgb, true, srgb)?;
            let summary = inspect_ktx2(&ktx2_bytes)?;
            out.push(PackCompressedTexture {
                asset_name: asset.name.clone(),
                uri: tex.uri.clone(),
                format,
                width: summary.pixel_width,
                height: summary.pixel_height,
                mip_levels: summary.level_count,
                ktx2_bytes,
            });
        }
    }
    Ok(out)
}

/// Authoring builder for `MOLDPAK1` archives supporting optional [`WorldPhysicsNav`] and GPU
/// block-compressed KTX2 (`BC1`/`BC4`/`BC5`/`BC7`/`ETC2`) texture packing while preserving full
/// backward compatibility with legacy PNG packs.
#[derive(Clone, Debug, Default)]
pub struct MoldPackBuilder {
    pub pack: MoldPack,
    pub world_data: WorldPhysicsNav,
    pub compressed_textures: Vec<PackCompressedTexture>,
}

impl MoldPackBuilder {
    /// Create an empty [`MoldPackBuilder`].
    pub fn new() -> Self {
        Self::default()
    }

    /// Wrap an existing [`MoldPack`] for optional KTX2 compression or world physics/nav packing.
    pub fn from_pack(pack: MoldPack) -> Self {
        Self {
            pack,
            world_data: WorldPhysicsNav::default(),
            compressed_textures: Vec::new(),
        }
    }

    /// Append a [`PackAsset`] to the pack.
    pub fn add_asset(&mut self, asset: PackAsset) -> &mut Self {
        self.pack.assets.push(asset);
        self
    }

    /// Append a [`PackScene`] to the pack.
    pub fn add_scene(&mut self, scene: PackScene) -> &mut Self {
        self.pack.scenes.push(scene);
        self
    }

    /// Attach optional [`WorldPhysicsNav`] (`TrimeshBvh` & `NavMesh`) records.
    pub fn with_world_data(&mut self, world: WorldPhysicsNav) -> &mut Self {
        self.world_data = world;
        self
    }

    /// Compress all embedded PNG textures across `self.pack.assets` into KTX2 (`BC1`/`BC4`/`BC5`)
    /// with full mipmap chains, populating [`Self::compressed_textures`] and returning the count of
    /// compressed textures generated. Legacy PNGs remain intact for backward compatibility unless
    /// [`Self::strip_legacy_pngs`] is explicitly called.
    pub fn compress_textures_ktx2(&mut self) -> Result<usize, ModelError> {
        let compressed = compress_pack_textures_ktx2(&self.pack)?;
        let count = compressed.len();
        self.compressed_textures = compressed;
        Ok(count)
    }

    /// Compress all embedded PNG textures across `self.pack.assets` into high-quality KTX2
    /// (`BC7` for albedo/emissive/linear color, `BC5` for normals, `BC4` for AO/single-channel)
    /// with full mipmap chains.
    pub fn compress_textures_ktx2_bc7(&mut self) -> Result<usize, ModelError> {
        let compressed = compress_pack_textures_ktx2_bc7(&self.pack)?;
        let count = compressed.len();
        self.compressed_textures = compressed;
        Ok(count)
    }

    /// Compress all embedded PNG textures across `self.pack.assets` into mobile/WebGL2-native
    /// KTX2 ETC2 RGB8 (`Ktx2Etc2Srgb` for albedo/emissive, `Ktx2Etc2Unorm` for linear maps) with
    /// full mipmap chains (`6×` VRAM compression vs RGBA8).
    pub fn compress_textures_ktx2_etc2(&mut self) -> Result<usize, ModelError> {
        let compressed = compress_pack_textures_ktx2_etc2(&self.pack)?;
        let count = compressed.len();
        self.compressed_textures = compressed;
        Ok(count)
    }

    /// Optionally remove legacy PNG blobs from `self.pack.assets` after KTX2 compression for
    /// KTX2-only shipping archives.
    pub fn strip_legacy_pngs(&mut self) -> &mut Self {
        for asset in &mut self.pack.assets {
            asset.textures.clear();
        }
        self
    }

    /// Serialize the pack into a deterministic `MOLDPAK1` binary buffer, setting
    /// [`MOLDPAK_FLAG_WORLD_PHYSICS_NAV`] and/or [`MOLDPAK_FLAG_COMPRESSED_TEXTURES`] when their
    /// respective sections are non-empty.
    pub fn to_bytes(&self) -> Result<Vec<u8>, ModelError> {
        self.pack
            .to_bytes_with_extensions(&self.world_data, &self.compressed_textures)
            .map_err(|e| invalid(format!("MOLDPAK1 encoding failed: {e}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::character_skin::{
        AnimationPreset, AutoSkinOptions, MorphPreset, RigPreset, add_or_replace_morph_target,
        auto_bind, preset_bones, procedural_clip, procedural_morph_target,
    };
    use crate::game::export::{AlphaMode, EmbeddedTextures, TextureReference};
    use crate::{Operation, Primitive, plan_and_evaluate};
    use mold_runtime::moldpack::fnv1a64;

    fn make_box(size: [f32; 3], subdivide_segments: u32) -> PolyMesh {
        let (_, base) = plan_and_evaluate(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box { size }),
        )
        .unwrap();
        if subdivide_segments <= 1 {
            return base;
        }
        let faces = base.faces.keys().copied().collect();
        let (_, subdivided) = plan_and_evaluate(
            &base,
            &Operation::SubdivideFaces {
                faces,
                segments: subdivide_segments,
            },
        )
        .unwrap();
        subdivided
    }

    fn make_test_png(rgba: [u8; 4]) -> Vec<u8> {
        let mut bytes = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut bytes, 2, 2);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().unwrap();
            let pixels: Vec<u8> = std::iter::repeat_n(rgba, 4).flatten().collect();
            writer.write_image_data(&pixels).unwrap();
        }
        bytes
    }

    #[test]
    fn moldpack_roundtrip_static_pbr_vcolor_lods_colliders_skin_morphs_and_scene() {
        // 1. Static asset with 4-PNG PBR material, COLOR_0 vertex colors, LOD1, and collider.
        let mut prop_lod0 = make_box([1.2, 0.8, 1.0], 2);
        for (&face_id, face) in &prop_lod0.faces {
            let corner_colors: Vec<[f32; 4]> = (0..face.vertices.len())
                .map(|i| {
                    let t = i as f32 / face.vertices.len().max(1) as f32;
                    [0.2 + 0.6 * t, 0.4, 0.9 - 0.5 * t, 1.0]
                })
                .collect();
            prop_lod0
                .game_attributes
                .colors
                .insert(face_id, corner_colors);
        }
        let prop_lod1 = make_box([1.2, 0.8, 1.0], 1);
        let prop_col = make_box([1.25, 0.85, 1.05], 1);

        let mut prop_materials = BTreeMap::new();
        prop_materials.insert(
            0,
            Material {
                name: Some("weathered_crate".into()),
                base_color: [0.85, 0.8, 0.75, 1.0],
                metallic: 0.15,
                roughness: 0.65,
                double_sided: true,
                alpha_mode: Some(AlphaMode::Mask),
                alpha_cutoff: 0.4,
                base_color_texture: Some(TextureReference {
                    uri: "crate_albedo.png".into(),
                    tex_coord: 0,
                }),
                metallic_roughness_texture: Some(TextureReference {
                    uri: "crate_mr.png".into(),
                    tex_coord: 0,
                }),
                normal_texture: Some(TextureReference {
                    uri: "crate_normal.png".into(),
                    tex_coord: 0,
                }),
                emissive_factor: [0.05, 0.02, 0.0],
                normal_scale: Some(0.85),
                occlusion_texture: Some(TextureReference {
                    uri: "crate_ao.png".into(),
                    tex_coord: 0,
                }),
                occlusion_strength: Some(0.9),
                ..Material::default()
            },
        );

        let mut prop_textures = EmbeddedTextures::new();
        prop_textures.insert(
            "crate_albedo.png".into(),
            make_test_png([210, 180, 140, 255]),
        );
        prop_textures.insert("crate_mr.png".into(), make_test_png([0, 165, 38, 255]));
        prop_textures.insert(
            "crate_normal.png".into(),
            make_test_png([128, 128, 255, 255]),
        );
        prop_textures.insert("crate_ao.png".into(), make_test_png([220, 220, 220, 255]));

        let prop_asset = pack_asset_from_mesh(
            "crate_hero",
            &prop_lod0,
            &[(1, prop_lod1, 0.015, 3.5)],
            &[("crate_hull".into(), "convex_hull".into(), prop_col)],
            &prop_materials,
            &prop_textures,
            None,
        )
        .unwrap();

        assert_eq!(prop_asset.textures.len(), 4);
        assert_eq!(prop_asset.lods.len(), 2);
        assert_eq!(
            prop_asset.lods[0].colors.len(),
            prop_asset.lods[0].positions.len()
        );
        assert!(prop_asset.lods[1].colors.is_empty());
        assert_eq!(prop_asset.colliders.len(), 1);
        assert!(prop_asset.skin.is_none());

        // 2. Skinned + morphed + animated asset.
        let char_mesh = make_box([0.8, 0.8, 2.4], 3);
        let bones = preset_bones(&char_mesh, RigPreset::SpineChain, Some(4)).unwrap();
        let mut def = auto_bind(&char_mesh, 1, bones, &AutoSkinOptions::default())
            .unwrap()
            .definition;
        let inflate =
            procedural_morph_target(&char_mesh, MorphPreset::Inflate, "inflate", 0.6).unwrap();
        add_or_replace_morph_target(&char_mesh, 1, &mut def, inflate).unwrap();

        let mut clip =
            procedural_clip(&def, AnimationPreset::WindSway, 1.5, 0.8, Some("sway")).unwrap();
        if let Some(mid) = clip.keys.get_mut(1) {
            mid.pose.morph_weights.insert("inflate".into(), 0.75);
        }
        def.clips.push(clip);

        let char_asset = pack_asset_from_mesh(
            "banner_pole",
            &char_mesh,
            &[],
            &[],
            &BTreeMap::new(),
            &EmbeddedTextures::new(),
            Some(&def),
        )
        .unwrap();

        let skin = char_asset.skin.as_ref().unwrap();
        let v_count = char_asset.lods[0].positions.len();
        assert_eq!(skin.bones.len(), 4);
        assert_eq!(skin.joints.len(), v_count);
        assert_eq!(skin.weights.len(), v_count);
        assert_eq!(skin.morph_targets.len(), 1);
        assert_eq!(skin.morph_targets[0].position_deltas.len(), v_count);
        assert_eq!(skin.morph_targets[0].normal_deltas.len(), v_count);
        assert_eq!(skin.clips.len(), 1);

        // 3. Instanced PackScene.
        let scene = PackScene {
            name: "courtyard".into(),
            bounds: ([-5.0, -5.0, 0.0], [5.0, 5.0, 3.0]),
            instances: vec![
                PackSceneInstance {
                    name: "crate_01".into(),
                    prototype: "crate_hero".into(),
                    layer: "props".into(),
                    translation: [1.5, -2.0, 0.5],
                    rotation_quat: [0.0, 0.0, 0.0, 1.0],
                    scale: [1.0, 1.0, 1.0],
                    matrix: [
                        1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 1.5, -2.0, 0.5,
                        1.0,
                    ],
                },
                PackSceneInstance {
                    name: "banner_01".into(),
                    prototype: "banner_pole".into(),
                    layer: "animated".into(),
                    translation: [-1.0, 0.5, 0.0],
                    rotation_quat: [0.0, 0.0, 0.707_106_77, 0.707_106_77],
                    scale: [1.0, 1.0, 1.2],
                    matrix: [
                        0.0, 1.0, 0.0, 0.0, -1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.2, 0.0, -1.0, 0.5,
                        0.0, 1.0,
                    ],
                },
            ],
        };

        let original = MoldPack {
            assets: vec![prop_asset, char_asset],
            scenes: vec![scene],
        };

        let bytes = original.to_bytes().unwrap();
        let header = MoldPack::inspect_header(&bytes).unwrap();
        assert_eq!(header.version, MOLDPAK_VERSION);
        assert_eq!(header.flags, MOLDPAK_FLAG_INDEXED);
        assert_eq!(header.asset_count, 2);
        assert_eq!(header.scene_count, 1);
        assert_eq!(header.content_hash, fnv1a64(&bytes[MOLDPAK_HEADER_BYTES..]));
        assert_eq!(MoldPack::verify_checksum(&bytes).unwrap(), header);

        let decoded = MoldPack::from_bytes(&bytes).unwrap();
        assert_eq!(decoded, original);

        let index = MoldPack::inspect_index(&bytes).unwrap();
        assert_eq!(index.header, header);
        assert_eq!(index.assets.len(), 2);
        assert_eq!(index.scenes.len(), 1);
        assert_eq!(index.assets[0].name, "crate_hero");
        assert_eq!(index.assets[0].index, 0);
        assert_eq!(index.assets[1].name, "banner_pole");
        assert_eq!(index.assets[1].index, 1);
        assert_eq!(index.scenes[0].name, "courtyard");
        assert_eq!(index.scenes[0].index, 0);

        assert_eq!(
            MoldPack::load_asset_by_index(&bytes, 0).unwrap(),
            decoded.assets[0]
        );
        assert_eq!(
            MoldPack::load_asset_by_index(&bytes, 1).unwrap(),
            decoded.assets[1]
        );
        assert!(MoldPack::load_asset_by_index(&bytes, 2).is_err());

        assert_eq!(
            MoldPack::load_asset_by_name(&bytes, "crate_hero").unwrap(),
            decoded.assets[0]
        );
        assert_eq!(
            MoldPack::load_asset_by_name(&bytes, "banner_pole").unwrap(),
            decoded.assets[1]
        );
        assert!(MoldPack::load_asset_by_name(&bytes, "missing_asset").is_err());

        assert_eq!(
            MoldPack::load_scene_by_name(&bytes, "courtyard").unwrap(),
            decoded.scenes[0]
        );
        assert!(MoldPack::load_scene_by_name(&bytes, "missing_scene").is_err());
    }

    #[test]
    fn moldpack_unindexed_v1_backwards_compat_and_corrupt_directory_rejection() {
        let mesh = make_box([1.0, 1.0, 1.0], 1);
        let asset = pack_asset_from_mesh(
            "legacy_cube",
            &mesh,
            &[],
            &[],
            &BTreeMap::new(),
            &EmbeddedTextures::new(),
            None,
        )
        .unwrap();
        let pack = MoldPack {
            assets: vec![asset],
            scenes: vec![],
        };

        // 1. Legacy v1 unindexed (`flags == 0`) decodes identically via `from_bytes`.
        let unindexed = pack.to_bytes_unindexed().unwrap();
        let unindexed_header = MoldPack::inspect_header(&unindexed).unwrap();
        assert_eq!(unindexed_header.flags, 0);
        assert_eq!(
            MoldPack::verify_checksum(&unindexed).unwrap(),
            unindexed_header
        );
        assert_eq!(MoldPack::from_bytes(&unindexed).unwrap(), pack);
        assert!(
            MoldPack::inspect_index(&unindexed).is_err(),
            "inspect_index must reject unindexed v1 packs cleanly"
        );

        // 2. Corrupt directory byte_offset pointing past EOF must be rejected by both
        //    `inspect_index` and `from_bytes` (even with recomputed checksum).
        let indexed = pack.to_bytes().unwrap();
        let mut corrupt_oob = indexed.clone();
        // Directory starts at byte 32: asset_dir_count (4), name_len (4), "legacy_cube" (11),
        // then byte_offset (8) at offset 32 + 4 + 4 + 11 = 51.
        let offset_pos = MOLDPAK_HEADER_BYTES + 4 + 4 + "legacy_cube".len();
        let huge_offset = (corrupt_oob.len() as u64) + 1024;
        corrupt_oob[offset_pos..offset_pos + 8].copy_from_slice(&huge_offset.to_le_bytes());
        let recomputed = fnv1a64(&corrupt_oob[MOLDPAK_HEADER_BYTES..]);
        corrupt_oob[24..32].copy_from_slice(&recomputed.to_le_bytes());

        assert!(MoldPack::inspect_index(&corrupt_oob).is_err());
        assert!(MoldPack::load_asset_by_index(&corrupt_oob, 0).is_err());
        assert!(MoldPack::from_bytes(&corrupt_oob).is_err());

        // 3. Unknown header flag bits must be rejected.
        let mut bad_flags = indexed;
        bad_flags[12..16].copy_from_slice(&(MOLDPAK_FLAG_INDEXED | 0x8000).to_le_bytes());
        assert!(MoldPack::inspect_index(&bad_flags).is_err());
        assert!(MoldPack::from_bytes(&bad_flags).is_err());
    }

    #[test]
    fn moldpack_rejects_corrupt_hash_bad_magic_and_truncated_input() {
        let mesh = make_box([1.0, 1.0, 1.0], 1);
        let asset = pack_asset_from_mesh(
            "unit_cube",
            &mesh,
            &[],
            &[],
            &BTreeMap::new(),
            &EmbeddedTextures::new(),
            None,
        )
        .unwrap();
        let pack = MoldPack {
            assets: vec![asset],
            scenes: vec![],
        };
        let bytes = pack.to_bytes().unwrap();
        assert!(bytes.len() > MOLDPAK_HEADER_BYTES + 16);

        // 1. Flip 1 bit in payload -> checksum verification must fail.
        let mut corrupt = bytes.clone();
        let flip_idx = MOLDPAK_HEADER_BYTES + 4;
        corrupt[flip_idx] ^= 0x01;
        assert!(MoldPack::from_bytes(&corrupt).is_err());

        // 2. Truncated input (both mid-payload and sub-header) -> must fail.
        assert!(MoldPack::from_bytes(&bytes[..bytes.len() - 1]).is_err());
        assert!(MoldPack::from_bytes(&bytes[..MOLDPAK_HEADER_BYTES + 8]).is_err());
        assert!(MoldPack::from_bytes(&bytes[..MOLDPAK_HEADER_BYTES - 1]).is_err());
        assert!(MoldPack::inspect_header(&bytes[..16]).is_err());

        // 3. Wrong magic -> both inspect_header and from_bytes must fail.
        let mut bad_magic = bytes.clone();
        bad_magic[0..8].copy_from_slice(b"NOPEPAK1");
        assert!(MoldPack::inspect_header(&bad_magic).is_err());
        assert!(MoldPack::from_bytes(&bad_magic).is_err());

        // 4. Trailing bytes after valid payload (even with recomputed hash) -> must fail.
        let mut trailing = bytes.clone();
        trailing.push(0xAA);
        let recomputed = fnv1a64(&trailing[MOLDPAK_HEADER_BYTES..]);
        trailing[24..32].copy_from_slice(&recomputed.to_le_bytes());
        assert!(MoldPack::from_bytes(&trailing).is_err());
    }

    #[test]
    fn moldpack_parallel_encoding_is_bit_exact_with_sequential_for_four_assets() {
        let mut assets = Vec::with_capacity(4);
        for i in 0..4usize {
            let mut lod0 = make_box(
                [1.0 + 0.2 * i as f32, 0.8 + 0.1 * i as f32, 1.2],
                if i.is_multiple_of(2) { 2 } else { 3 },
            );
            if i.is_multiple_of(2) {
                for (&face_id, face) in &lod0.faces {
                    let colors = vec![[0.25 * (i + 1) as f32, 0.5, 0.75, 1.0]; face.vertices.len()];
                    lod0.game_attributes.colors.insert(face_id, colors);
                }
            }
            let lod1 = make_box([1.0 + 0.2 * i as f32, 0.8 + 0.1 * i as f32, 1.2], 1);
            let mut textures = EmbeddedTextures::new();
            textures.insert(
                format!("asset_{i}_albedo.png"),
                make_test_png([50 * (i as u8 + 1), 120, 180, 255]),
            );
            let mut materials = BTreeMap::new();
            materials.insert(
                0,
                Material {
                    name: Some(format!("mat_{i}")),
                    base_color: [0.2 * (i + 1) as f32, 0.5, 0.6, 1.0],
                    base_color_texture: Some(TextureReference {
                        uri: format!("asset_{i}_albedo.png"),
                        tex_coord: 0,
                    }),
                    ..Default::default()
                },
            );
            let asset = pack_asset_from_mesh(
                &format!("prop_{i}"),
                &lod0,
                &[(1, lod1, 0.01 * (i + 1) as f32, 2.0)],
                &[(
                    format!("col_{i}"),
                    "convex_hull".into(),
                    make_box([1.1, 0.9, 1.25], 1),
                )],
                &materials,
                &textures,
                None,
            )
            .unwrap();
            assets.push(asset);
        }

        let pack = MoldPack {
            assets,
            scenes: vec![PackScene {
                name: "yard".into(),
                bounds: ([-4.0, -4.0, 0.0], [4.0, 4.0, 2.0]),
                instances: vec![PackSceneInstance {
                    name: "inst_0".into(),
                    prototype: "prop_0".into(),
                    layer: "props".into(),
                    translation: [1.0, 2.0, 0.0],
                    rotation_quat: [0.0, 0.0, 0.0, 1.0],
                    scale: [1.0, 1.0, 1.0],
                    matrix: [
                        1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 1.0, 2.0, 0.0,
                        1.0,
                    ],
                }],
            }],
        };

        let par_indexed_a = pack.to_bytes().unwrap();
        let par_indexed_b = pack.to_bytes().unwrap();
        assert_eq!(par_indexed_a, par_indexed_b);
        assert_eq!(MoldPack::from_bytes(&par_indexed_a).unwrap(), pack);

        let par_unindexed_a = pack.to_bytes_unindexed().unwrap();
        let par_unindexed_b = pack.to_bytes_unindexed().unwrap();
        assert_eq!(par_unindexed_a, par_unindexed_b);
        assert_eq!(MoldPack::from_bytes(&par_unindexed_a).unwrap(), pack);
    }

    #[test]
    fn moldpack_extended_skin_ragdoll_capsules_and_sockets_roundtrip_and_compat() {
        use crate::character_skin::{RagdollOptions, fit_ragdoll_capsules};

        // Build a 13-bone biped character mesh with skin + clip.
        let char_mesh = make_box([1.4, 0.6, 1.8], 3);
        let bones = preset_bones(&char_mesh, RigPreset::Biped, None).unwrap();
        assert_eq!(bones.len(), 13);
        let mut def = auto_bind(&char_mesh, 1, bones, &AutoSkinOptions::default())
            .unwrap()
            .definition;
        let walk = procedural_clip(&def, AnimationPreset::WalkCycle, 1.0, 0.8, None).unwrap();
        def.clips.push(walk);

        // 1. Legacy skinned pack (empty ragdoll_capsules & sockets) keeps flags == MOLDPAK_FLAG_INDEXED (1).
        let legacy_asset = pack_asset_from_mesh(
            "biped_legacy",
            &char_mesh,
            &[],
            &[],
            &BTreeMap::new(),
            &EmbeddedTextures::new(),
            Some(&def),
        )
        .unwrap();
        let legacy_pack = MoldPack {
            assets: vec![legacy_asset],
            scenes: vec![],
        };
        let legacy_bytes = legacy_pack.to_bytes().unwrap();
        let legacy_header = MoldPack::inspect_header(&legacy_bytes).unwrap();
        assert_eq!(legacy_header.flags, MOLDPAK_FLAG_INDEXED);
        let legacy_decoded = MoldPack::from_bytes(&legacy_bytes).unwrap();
        assert_eq!(legacy_decoded, legacy_pack);
        let legacy_skin = legacy_decoded.assets[0].skin.as_ref().unwrap();
        assert!(legacy_skin.ragdoll_capsules.is_empty());
        assert!(legacy_skin.sockets.is_empty());

        // 2. Extended skinned pack with 13 ragdoll capsules + 4 sockets sets flags == 3.
        let ragdoll = fit_ragdoll_capsules(&char_mesh, &def, &RagdollOptions::default()).unwrap();
        assert_eq!(ragdoll.capsules.len(), 13);
        let pack_capsules: Vec<PackRagdollCapsule> = ragdoll
            .capsules
            .iter()
            .map(PackRagdollCapsule::from_bone_capsule)
            .collect();
        for (orig, packed) in ragdoll.capsules.iter().zip(&pack_capsules) {
            assert_eq!(&packed.to_bone_capsule(), orig);
        }

        let pack_sockets = vec![
            PackSocket {
                name: "hand_r_weapon".into(),
                bone_index: 8,
                bone_name: "forearm_r".into(),
                local_translation: [0.0, 0.04, -0.22],
                local_rotation_quat: [0.0, 0.0, 0.0, 1.0],
            },
            PackSocket {
                name: "hand_l_shield".into(),
                bone_index: 6,
                bone_name: "forearm_l".into(),
                local_translation: [0.0, -0.02, -0.20],
                local_rotation_quat: [0.0, 0.707_106_77, 0.0, 0.707_106_77],
            },
            PackSocket {
                name: "head_helmet".into(),
                bone_index: 4,
                bone_name: "head".into(),
                local_translation: [0.0, 0.0, 0.14],
                local_rotation_quat: [0.0, 0.0, 0.0, 1.0],
            },
            PackSocket {
                name: "chest_cape".into(),
                bone_index: 2,
                bone_name: "chest".into(),
                local_translation: [0.0, -0.15, 0.18],
                local_rotation_quat: [0.0, 0.0, 1.0, 0.0],
            },
        ];

        let mut ext_asset = pack_asset_from_mesh(
            "biped_hero",
            &char_mesh,
            &[],
            &[],
            &BTreeMap::new(),
            &EmbeddedTextures::new(),
            Some(&def),
        )
        .unwrap();
        {
            let skin = ext_asset.skin.as_mut().unwrap();
            skin.ragdoll_capsules = pack_capsules.clone();
            skin.sockets = pack_sockets.clone();
        }
        let ext_pack = MoldPack {
            assets: vec![ext_asset],
            scenes: vec![],
        };
        let ext_bytes = ext_pack.to_bytes().unwrap();
        let ext_header = MoldPack::inspect_header(&ext_bytes).unwrap();
        assert_eq!(
            ext_header.flags,
            MOLDPAK_FLAG_INDEXED | MOLDPAK_FLAG_EXTENDED_SKIN
        );
        assert_eq!(ext_header.flags, 3);

        let decoded_full = MoldPack::from_bytes(&ext_bytes).unwrap();
        assert_eq!(decoded_full, ext_pack);
        let decoded_skin = decoded_full.assets[0].skin.as_ref().unwrap();
        assert_eq!(decoded_skin.ragdoll_capsules.len(), 13);
        assert_eq!(decoded_skin.sockets.len(), 4);
        assert_eq!(decoded_skin.ragdoll_capsules, pack_capsules);
        assert_eq!(decoded_skin.sockets, pack_sockets);

        // Lazy O(1) load_asset_by_name and load_asset_by_index must decode extended skin identically.
        let lazy_named = MoldPack::load_asset_by_name(&ext_bytes, "biped_hero").unwrap();
        assert_eq!(lazy_named, ext_pack.assets[0]);
        let lazy_indexed = MoldPack::load_asset_by_index(&ext_bytes, 0).unwrap();
        assert_eq!(lazy_indexed, ext_pack.assets[0]);

        // Unindexed extended pack sets flags == MOLDPAK_FLAG_EXTENDED_SKIN (2) and roundtrips cleanly.
        let ext_unindexed = ext_pack.to_bytes_unindexed().unwrap();
        assert_eq!(
            MoldPack::inspect_header(&ext_unindexed).unwrap().flags,
            MOLDPAK_FLAG_EXTENDED_SKIN
        );
        assert_eq!(MoldPack::from_bytes(&ext_unindexed).unwrap(), ext_pack);

        // Corrupted checksum in extended payload must be rejected.
        let mut corrupted = ext_bytes.clone();
        let last = corrupted.len() - 1;
        corrupted[last] ^= 0x01;
        assert!(MoldPack::from_bytes(&corrupted).is_err());
    }
}
