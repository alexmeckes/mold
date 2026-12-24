//! Standalone `mold preview <file.moldpack | file.glb>` CLI and Studio 4.0 pack snapshot builder.
#[path = "preview_studio4.rs"]
mod studio4;

use crate::mcp::live_server::{self, LiveViewportServer};
use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64_STANDARD};
use mesh_model::{
    assembly::Frame,
    character_skin,
    game::export::{Material, TextureReference},
    import::ImportOptions,
    moldpack::{
        MOLDPAK_MAGIC, MoldPack, PackAsset, PackCollider, PackMesh, PackScene, PackSceneInstance,
        PackSkin, WorldPhysicsNav, pack_asset_from_mesh,
    },
};
use serde::Serialize;
use serde_json::{Map, Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::{self, Write},
    path::{Path, PathBuf},
};

const DEFAULT_BIND_ADDR: &str = "127.0.0.1";
const DEFAULT_PREVIEW_PORT: u16 = 8765;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PreviewLodSummary {
    pub level: u32,
    pub name: String,
    pub vertices: usize,
    pub triangles: usize,
    pub is_impostor: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PreviewSocketSummary {
    pub name: String,
    pub bone_index: u32,
    pub bone_name: String,
    pub world_position: [f32; 3],
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PreviewAssetSummary {
    pub index: usize,
    pub name: String,
    pub vertices: usize,
    pub triangles: usize,
    pub lods: usize,
    pub colliders: usize,
    pub textures: usize,
    pub has_skin: bool,
    pub has_colors: bool,
    #[serde(default)]
    pub has_wind_weights: bool,
    pub ragdoll_capsules: usize,
    pub sockets: usize,
    #[serde(default)]
    pub navmesh_polys: usize,
    #[serde(default)]
    pub navmesh_off_mesh_links: usize,
    #[serde(default)]
    pub clipping_penetrating_vertices: usize,
    #[serde(default)]
    pub trim_sheet_bleed_triangles: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub readability_score_pct: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub splatmap_uri: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lod_summaries: Vec<PreviewLodSummary>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub socket_summaries: Vec<PreviewSocketSummary>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PreviewSceneSummary {
    pub name: String,
    pub instances: usize,
}

#[derive(Clone, Debug)]
pub struct PreviewPayload {
    pub format: String,
    pub path: String,
    pub title: String,
    pub assets: Vec<PreviewAssetSummary>,
    pub scenes: Vec<PreviewSceneSummary>,
    pub total_vertices: usize,
    pub total_triangles: usize,
    pub total_textures: usize,
    pub manifest_json: String,
    pub summary_json: String,
    pub asset_snapshots: Vec<String>,
}

impl PreviewPayload {
    /// Start an embedded Mold • Studio 3.0 multi-asset HTTP/SSE pack viewer server.
    pub fn start_server(
        &self,
        bind_addr: &str,
        port: u16,
    ) -> std::result::Result<LiveViewportServer, String> {
        LiveViewportServer::start_pack_viewer(
            bind_addr,
            port,
            self.title.clone(),
            self.manifest_json.clone(),
            self.asset_snapshots.clone(),
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PreviewArgs {
    path: PathBuf,
    bind: String,
    port: u16,
    no_open: bool,
    dump_summary: bool,
    clip_audit: bool,
}

fn preview_usage() -> &'static str {
    "usage: mold preview <PATH> [--port PORT] [--bind ADDR] [--no-open] [--dump-summary] [--clip-audit]"
}

fn parse_preview_args(
    args: impl IntoIterator<Item = String>,
) -> std::result::Result<PreviewArgs, String> {
    let mut iter = args.into_iter();
    let mut path: Option<PathBuf> = None;
    let mut bind: Option<String> = None;
    let mut port: Option<u16> = None;
    let mut no_open = false;
    let mut dump_summary = false;
    let mut clip_audit = false;

    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--port" if port.is_none() => {
                let raw = iter.next().ok_or_else(|| preview_usage().to_owned())?;
                port = Some(raw.parse::<u16>().map_err(|_| preview_usage().to_owned())?);
            }
            "--bind" if bind.is_none() => {
                let raw = iter.next().ok_or_else(|| preview_usage().to_owned())?;
                if raw.is_empty() {
                    return Err(preview_usage().to_owned());
                }
                bind = Some(raw);
            }
            "--no-open" if !no_open => no_open = true,
            "--dump-summary" if !dump_summary => dump_summary = true,
            "--clip-audit" if !clip_audit => clip_audit = true,
            other if other.starts_with('-') => return Err(preview_usage().to_owned()),
            positional if path.is_none() => path = Some(PathBuf::from(positional)),
            _ => return Err(preview_usage().to_owned()),
        }
    }

    let path = path.ok_or_else(|| preview_usage().to_owned())?;
    Ok(PreviewArgs {
        path,
        bind: bind.unwrap_or_else(|| DEFAULT_BIND_ADDR.to_owned()),
        port: port.unwrap_or(DEFAULT_PREVIEW_PORT),
        no_open,
        dump_summary,
        clip_audit,
    })
}

fn sanitize_asset_name(raw: &str) -> String {
    let cleaned: String = raw.chars().filter(|c| !c.is_control()).take(128).collect();
    if cleaned.is_empty() {
        "glb_asset".to_owned()
    } else {
        cleaned
    }
}

fn fallback_triangle_normal(a: [f32; 3], b: [f32; 3], c: [f32; 3]) -> [f32; 3] {
    let e1 = [
        f64::from(b[0]) - f64::from(a[0]),
        f64::from(b[1]) - f64::from(a[1]),
        f64::from(b[2]) - f64::from(a[2]),
    ];
    let e2 = [
        f64::from(c[0]) - f64::from(a[0]),
        f64::from(c[1]) - f64::from(a[1]),
        f64::from(c[2]) - f64::from(a[2]),
    ];
    let nx = e1[1] * e2[2] - e1[2] * e2[1];
    let ny = e1[2] * e2[0] - e1[0] * e2[2];
    let nz = e1[0] * e2[1] - e1[1] * e2[0];
    let len = (nx * nx + ny * ny + nz * nz).sqrt();
    if len.is_finite() && len > 1e-12 {
        [(nx / len) as f32, (ny / len) as f32, (nz / len) as f32]
    } else {
        [0.0, 0.0, 1.0]
    }
}

type ExtractedTriangles = (Vec<[u32; 3]>, Vec<[[f32; 3]; 3]>, Vec<u32>);

fn extract_triangles_and_normals(mesh: &PackMesh) -> ExtractedTriangles {
    let v_count = mesh.positions.len();
    let has_normals = mesh.normals.len() == v_count;
    let raw_tris = mesh.indices.as_chunks::<3>().0;
    let mut triangles = Vec::with_capacity(raw_tris.len());
    let mut corner_normals = Vec::with_capacity(raw_tris.len());
    let mut valid_source_indices = Vec::with_capacity(raw_tris.len());

    for (src_tri_idx, &[a, b, c]) in raw_tris.iter().enumerate() {
        let (ia, ib, ic) = (a as usize, b as usize, c as usize);
        if ia >= v_count || ib >= v_count || ic >= v_count {
            continue;
        }
        triangles.push([a, b, c]);
        let norms = if has_normals {
            [mesh.normals[ia], mesh.normals[ib], mesh.normals[ic]]
        } else {
            let n = fallback_triangle_normal(
                mesh.positions[ia],
                mesh.positions[ib],
                mesh.positions[ic],
            );
            [n, n, n]
        };
        corner_normals.push(norms);
        valid_source_indices.push(src_tri_idx);
    }

    let mut raw_tri_materials = vec![0u32; raw_tris.len()];
    for sub in &mesh.submeshes {
        let start = (sub.index_offset as usize) / 3;
        let count = (sub.index_count as usize) / 3;
        let end = start.saturating_add(count).min(raw_tris.len());
        for slot in &mut raw_tri_materials[start..end] {
            *slot = sub.material_slot;
        }
    }
    let triangle_materials = valid_source_indices
        .into_iter()
        .map(|src_idx| raw_tri_materials[src_idx])
        .collect();

    (triangles, corner_normals, triangle_materials)
}

fn collect_unique_edges(triangles: &[[u32; 3]]) -> Vec<[u32; 2]> {
    let mut edges = BTreeSet::new();
    for &[a, b, c] in triangles {
        for (u, v) in [(a, b), (b, c), (c, a)] {
            if u != v {
                edges.insert(if u < v { [u, v] } else { [v, u] });
            }
        }
    }
    edges.into_iter().collect()
}

fn material_to_json_props(slot: u32, mat: &Material) -> Value {
    let fallback = format!("material_{slot}");
    let name = mat.name.as_deref().unwrap_or(&fallback);
    let mut props = Map::new();
    props.insert("name".to_owned(), json!(name));
    props.insert("base_color".to_owned(), json!(mat.base_color));
    props.insert("metallic".to_owned(), json!(mat.metallic));
    props.insert("roughness".to_owned(), json!(mat.roughness));
    props.insert("emissive_factor".to_owned(), json!(mat.emissive_factor));
    if let Some(tex) = &mat.base_color_texture {
        props.insert("base_color_texture".to_owned(), json!(tex.uri));
    }
    if let Some(tex) = &mat.metallic_roughness_texture {
        props.insert("metallic_roughness_texture".to_owned(), json!(tex.uri));
    }
    if let Some(tex) = &mat.normal_texture {
        props.insert("normal_texture".to_owned(), json!(tex.uri));
    }
    if let Some(tex) = &mat.occlusion_texture {
        props.insert("occlusion_texture".to_owned(), json!(tex.uri));
    }
    Value::Object(props)
}

fn infer_texture_kinds_from_materials<'a>(
    materials: impl Iterator<Item = &'a Material>,
) -> BTreeMap<String, &'static str> {
    let mut kinds = BTreeMap::new();
    for mat in materials {
        if let Some(tex) = &mat.base_color_texture {
            kinds.entry(tex.uri.clone()).or_insert("albedo");
        }
        if let Some(tex) = &mat.metallic_roughness_texture {
            kinds.entry(tex.uri.clone()).or_insert("metallic_roughness");
        }
        if let Some(tex) = &mat.normal_texture {
            kinds.entry(tex.uri.clone()).or_insert("normal");
        }
        if let Some(tex) = &mat.occlusion_texture {
            kinds.entry(tex.uri.clone()).or_insert("ao");
        }
    }
    kinds
}

fn pack_collider_to_json(col: &PackCollider) -> Value {
    let v_count = col.positions.len();
    let mut edge_set = BTreeSet::new();
    let mut valid_tris = 0usize;
    for &[a, b, c] in col.indices.as_chunks::<3>().0 {
        if (a as usize) >= v_count || (b as usize) >= v_count || (c as usize) >= v_count {
            continue;
        }
        valid_tris += 1;
        for (u, v) in [(a, b), (b, c), (c, a)] {
            if u != v {
                edge_set.insert(if u < v { [u, v] } else { [v, u] });
            }
        }
    }
    let edges: Vec<[u32; 2]> = edge_set.into_iter().collect();
    json!({
        "name": col.name,
        "kind": col.kind,
        "vertices": col.positions.len(),
        "triangles": valid_tris,
        "bounds": {
            "min": col.bounds.0,
            "max": col.bounds.1,
        },
        "positions": col.positions,
        "edges": edges,
    })
}

fn is_impostor_lod(lod: &PackMesh, level: u32) -> bool {
    level >= 2 || lod.name.to_ascii_lowercase().contains("impostor")
}

fn identity_mat4() -> [f32; 16] {
    [
        1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
    ]
}

fn pack_skin_to_skeleton_json(
    skin: &PackSkin,
    vertex_count: usize,
) -> Option<(Value, Vec<PreviewSocketSummary>)> {
    if skin.bones.is_empty() {
        return None;
    }

    let bones: Vec<character_skin::Bone> = skin
        .bones
        .iter()
        .map(|b| character_skin::Bone {
            name: b.name.clone(),
            parent: b.parent,
            rest_local: Frame {
                translation: b.rest_translation,
                rotation: b.rest_rotation,
            },
        })
        .collect();

    let mut children: Vec<Vec<usize>> = vec![Vec::new(); bones.len()];
    for (i, bone) in bones.iter().enumerate() {
        if let Some(parent) = bone.parent
            && (parent as usize) < bones.len()
        {
            children[parent as usize].push(i);
        }
    }

    let (rest_heads, rest_tails) = live_server::compute_bone_heads_tails(&bones, &children, None);
    let rest_world_mats = live_server::compute_bone_rest_world_matrices(&bones);
    let bones_json: Vec<Value> = bones
        .iter()
        .enumerate()
        .map(|(i, bone)| {
            json!({
                "index": i,
                "name": bone.name,
                "parent": bone.parent,
                "head": rest_heads[i],
                "tail": rest_tails[i],
                "rest_world_matrix": rest_world_mats[i],
            })
        })
        .collect();

    let temp_def = character_skin::Definition {
        version: 1,
        binding: character_skin::Binding {
            source_revision: 0,
            vertex_count,
            topology_fingerprint: String::new(),
            rest_fingerprint: String::new(),
        },
        bones: bones.clone(),
        weights: Vec::new(),
        morph_targets: Vec::new(),
        clips: Vec::new(),
    };

    let morph_targets_json: Vec<Value> = skin
        .morph_targets
        .iter()
        .map(|target| {
            let deltas: Vec<Value> = target
                .position_deltas
                .iter()
                .enumerate()
                .take(vertex_count)
                .filter_map(|(vi, &d)| {
                    if d.iter().all(|v| v.is_finite())
                        && (d[0].abs() > 1e-7 || d[1].abs() > 1e-7 || d[2].abs() > 1e-7)
                    {
                        Some(json!([vi, d[0], d[1], d[2]]))
                    } else {
                        None
                    }
                })
                .collect();
            json!({
                "name": target.name,
                "deltas": deltas,
            })
        })
        .collect();

    let clips: Vec<&str> = skin.clips.iter().map(|c| c.name.as_str()).collect();
    let clip_tracks: Vec<Value> = skin
        .clips
        .iter()
        .map(|clip| {
            let mut sorted_keys: Vec<&character_skin::PoseKey> =
                clip.keys.iter().filter(|k| k.time.is_finite()).collect();
            sorted_keys.sort_by(|a, b| a.time.total_cmp(&b.time));
            let duration = sorted_keys.last().map_or(0.0_f32, |k| k.time.max(0.0));
            let mut keys_json = Vec::with_capacity(sorted_keys.len());
            let mut skin_matrices = Vec::with_capacity(sorted_keys.len());
            let mut morph_weights = Vec::with_capacity(sorted_keys.len());
            for key in sorted_keys {
                let (heads, tails) = live_server::compute_bone_heads_tails(
                    &bones,
                    &children,
                    Some(&key.pose.local_transforms),
                );
                keys_json.push(json!({
                    "time": key.time,
                    "heads": heads,
                    "tails": tails,
                }));
                skin_matrices.push(character_skin::skin_matrices_for_pose(&temp_def, &key.pose));
                let frame_morphs: Vec<f32> = skin
                    .morph_targets
                    .iter()
                    .map(|m| key.pose.morph_weights.get(&m.name).copied().unwrap_or(0.0))
                    .collect();
                morph_weights.push(frame_morphs);
            }
            json!({
                "name": clip.name,
                "duration": duration,
                "keys": keys_json,
                "skin_matrices": skin_matrices,
                "morph_weights": morph_weights,
            })
        })
        .collect();

    let ragdoll_capsules_json: Vec<Value> = skin
        .ragdoll_capsules
        .iter()
        .map(live_server::ragdoll_capsule_to_json)
        .collect();
    let mut socket_summaries = Vec::with_capacity(skin.sockets.len());
    let sockets_json: Vec<Value> = skin
        .sockets
        .iter()
        .map(|sock| {
            let bone_mat = rest_world_mats
                .get(sock.bone_index as usize)
                .copied()
                .unwrap_or_else(identity_mat4);
            let world_position = transform_point_col_major(&bone_mat, sock.local_translation);
            socket_summaries.push(PreviewSocketSummary {
                name: sock.name.clone(),
                bone_index: sock.bone_index,
                bone_name: sock.bone_name.clone(),
                world_position,
            });
            let mut val = live_server::socket_to_json(sock);
            if let Some(obj) = val.as_object_mut() {
                obj.insert("world_position".to_owned(), json!(world_position));
            }
            val
        })
        .collect();

    Some((
        json!({
            "bone_count": bones.len(),
            "clip_count": skin.clips.len(),
            "morph_target_count": skin.morph_targets.len(),
            "bones": bones_json,
            "clips": clips,
            "clip_tracks": clip_tracks,
            "skin_joints": skin.joints,
            "skin_weights": skin.weights,
            "morph_targets": morph_targets_json,
            "ragdoll_capsules": ragdoll_capsules_json,
            "sockets": sockets_json,
        }),
        socket_summaries,
    ))
}

fn select_lod0(asset: &PackAsset) -> Option<(usize, &PackMesh)> {
    asset
        .lods
        .iter()
        .enumerate()
        .find(|(_, l)| l.lod_level == 0)
        .or_else(|| asset.lods.first().map(|l| (0, l)))
}

fn pack_asset_to_snapshot(
    asset: &PackAsset,
    view_index: usize,
    backend_label: &str,
    world: Option<&WorldPhysicsNav>,
    force_clip_audit: bool,
) -> std::result::Result<(PreviewAssetSummary, String), String> {
    let Some((lod0_idx, lod0)) = select_lod0(asset) else {
        let empty = live_server::empty_snapshot_json(&asset.name, view_index as u64, backend_label);
        let summary = PreviewAssetSummary {
            index: view_index,
            name: asset.name.clone(),
            vertices: 0,
            triangles: 0,
            lods: 0,
            colliders: asset.colliders.len(),
            textures: asset.textures.len(),
            has_skin: asset.skin.as_ref().is_some_and(|s| !s.bones.is_empty()),
            has_colors: false,
            has_wind_weights: false,
            ragdoll_capsules: asset.skin.as_ref().map_or(0, |s| s.ragdoll_capsules.len()),
            sockets: asset.skin.as_ref().map_or(0, |s| s.sockets.len()),
            navmesh_polys: 0,
            navmesh_off_mesh_links: 0,
            clipping_penetrating_vertices: 0,
            trim_sheet_bleed_triangles: 0,
            readability_score_pct: None,
            splatmap_uri: None,
            lod_summaries: Vec::new(),
            socket_summaries: Vec::new(),
        };
        return Ok((summary, empty));
    };

    let (triangles, corner_normals, triangle_materials) = extract_triangles_and_normals(lod0);
    let edges = collect_unique_edges(&triangles);
    let has_uvs = !lod0.uvs.is_empty() && lod0.uvs.len() == lod0.positions.len();
    let corner_uvs: Vec<[[f32; 2]; 3]> = if has_uvs {
        triangles
            .iter()
            .map(|&[a, b, c]| {
                [
                    lod0.uvs[a as usize],
                    lod0.uvs[b as usize],
                    lod0.uvs[c as usize],
                ]
            })
            .collect()
    } else {
        Vec::new()
    };
    let has_colors = !lod0.colors.is_empty() && lod0.colors.len() == lod0.positions.len();
    let corner_colors: Vec<[[f32; 4]; 3]> = if has_colors {
        triangles
            .iter()
            .map(|&[a, b, c]| {
                [
                    lod0.colors[a as usize],
                    lod0.colors[b as usize],
                    lod0.colors[c as usize],
                ]
            })
            .collect()
    } else {
        Vec::new()
    };

    let mut triangle_faces = Vec::with_capacity(triangles.len());
    let mut faces = Vec::with_capacity(triangles.len());
    for (tri_i, &mat_slot) in triangle_materials.iter().enumerate() {
        let fid = (tri_i + 1).to_string();
        triangle_faces.push(fid.clone());
        faces.push(json!({
            "id": fid,
            "vertex_count": 3,
            "hole_count": 0,
            "material": mat_slot,
            "quad_diagonal": Value::Null,
            "shading": "Smooth",
        }));
    }

    let mut slot_to_mat: BTreeMap<u32, &Material> = BTreeMap::new();
    for lod in &asset.lods {
        for sub in &lod.submeshes {
            if let Some(mat) = asset.materials.get(sub.material_index as usize) {
                slot_to_mat.entry(sub.material_slot).or_insert(mat);
            }
        }
    }
    for (idx, mat) in asset.materials.iter().enumerate() {
        slot_to_mat.entry(idx as u32).or_insert(mat);
    }
    let mut material_properties = Map::new();
    for (&slot, mat) in &slot_to_mat {
        material_properties.insert(slot.to_string(), material_to_json_props(slot, mat));
    }

    let tex_kind_hints = infer_texture_kinds_from_materials(asset.materials.iter());
    let embedded_textures: Vec<Value> = asset
        .textures
        .iter()
        .map(|tex| {
            let kind = tex_kind_hints
                .get(&tex.uri)
                .copied()
                .unwrap_or_else(|| live_server::infer_texture_kind(&tex.uri));
            let encoded = BASE64_STANDARD.encode(&tex.png_bytes);
            json!({
                "uri": tex.uri,
                "kind": kind,
                "byte_length": tex.png_bytes.len(),
                "data_url": format!("data:image/png;base64,{encoded}"),
            })
        })
        .collect();

    let mut lod_summaries = Vec::with_capacity(asset.lods.len());
    lod_summaries.push(PreviewLodSummary {
        level: lod0.lod_level,
        name: lod0.name.clone(),
        vertices: lod0.positions.len(),
        triangles: triangles.len(),
        is_impostor: is_impostor_lod(lod0, lod0.lod_level),
    });

    let mut lods_json = Vec::new();
    for (i, lod) in asset.lods.iter().enumerate() {
        if i == lod0_idx {
            continue;
        }
        let (lod_tris, lod_norms, lod_tri_mats) = extract_triangles_and_normals(lod);
        let level = if lod.lod_level > 0 {
            lod.lod_level
        } else {
            u32::try_from(i).unwrap_or(1)
        };
        let impostor = is_impostor_lod(lod, level);
        let lod_has_uvs = !lod.uvs.is_empty() && lod.uvs.len() == lod.positions.len();
        let lod_corner_uvs: Vec<[[f32; 2]; 3]> = if lod_has_uvs {
            lod_tris
                .iter()
                .map(|&[a, b, c]| {
                    [
                        lod.uvs[a as usize],
                        lod.uvs[b as usize],
                        lod.uvs[c as usize],
                    ]
                })
                .collect()
        } else {
            Vec::new()
        };
        let lod_has_colors = !lod.colors.is_empty() && lod.colors.len() == lod.positions.len();
        let lod_corner_colors: Vec<[[f32; 4]; 3]> = if lod_has_colors {
            lod_tris
                .iter()
                .map(|&[a, b, c]| {
                    [
                        lod.colors[a as usize],
                        lod.colors[b as usize],
                        lod.colors[c as usize],
                    ]
                })
                .collect()
        } else {
            Vec::new()
        };
        lod_summaries.push(PreviewLodSummary {
            level,
            name: lod.name.clone(),
            vertices: lod.positions.len(),
            triangles: lod_tris.len(),
            is_impostor: impostor,
        });
        let mut lod_obj = json!({
            "level": level,
            "name": lod.name,
            "is_impostor": impostor,
            "vertices": lod.positions.len(),
            "target_triangles": lod_tris.len(),
            "actual_triangles": lod_tris.len(),
            "max_distance_error": lod.max_distance_error,
            "max_normal_error_deg": lod.max_normal_error_deg,
            "positions": lod.positions,
            "triangles": lod_tris,
            "corner_normals": lod_norms,
            "triangle_materials": lod_tri_mats,
            "has_vertex_colors": lod_has_colors,
        });
        if let Some(map) = lod_obj.as_object_mut() {
            if lod_has_uvs {
                map.insert("corner_uvs".to_owned(), json!(lod_corner_uvs));
            }
            if lod_has_colors {
                map.insert("colors".to_owned(), json!(lod.colors));
                map.insert("corner_colors".to_owned(), json!(lod_corner_colors));
            }
        }
        lods_json.push(lod_obj);
    }

    let colliders_json: Vec<Value> = asset.colliders.iter().map(pack_collider_to_json).collect();
    let (skeleton, socket_summaries) = match asset
        .skin
        .as_ref()
        .and_then(|s| pack_skin_to_skeleton_json(s, lod0.positions.len()))
    {
        Some((skel, socks)) => (Some(skel), socks),
        None => (None, Vec::new()),
    };
    let bounds = live_server::compute_bounds(&lod0.positions);

    let mut root = Map::new();
    root.insert("document".to_owned(), json!(asset.name));
    root.insert("revision".to_owned(), json!(view_index.to_string()));
    root.insert("backend".to_owned(), json!(backend_label));
    root.insert("positions".to_owned(), json!(lod0.positions));
    root.insert("corner_uvs".to_owned(), json!(corner_uvs));
    root.insert("triangles".to_owned(), json!(triangles));
    root.insert("edges".to_owned(), json!(edges));
    root.insert("triangle_faces".to_owned(), json!(triangle_faces));
    root.insert("faces".to_owned(), Value::Array(faces));
    root.insert("edge_count".to_owned(), json!(edges.len()));
    root.insert("corner_normals".to_owned(), json!(corner_normals));
    root.insert("has_vertex_colors".to_owned(), json!(has_colors));
    if has_colors {
        root.insert("colors".to_owned(), json!(lod0.colors));
    }
    root.insert("corner_colors".to_owned(), json!(corner_colors));
    root.insert("bounds".to_owned(), bounds);
    root.insert(
        "viewer".to_owned(),
        json!({ "material_properties": material_properties }),
    );
    root.insert("face_roles".to_owned(), json!({}));
    root.insert("roles".to_owned(), json!([]));
    root.insert("lods".to_owned(), Value::Array(lods_json));
    root.insert("lod_summaries".to_owned(), json!(lod_summaries));
    if !socket_summaries.is_empty() {
        root.insert("sockets".to_owned(), json!(socket_summaries));
    }
    root.insert("colliders".to_owned(), Value::Array(colliders_json));
    let owned_materials: BTreeMap<u32, Material> = slot_to_mat
        .iter()
        .map(|(&slot, &mat)| (slot, mat.clone()))
        .collect();
    let owned_textures: BTreeMap<String, Vec<u8>> = asset
        .textures
        .iter()
        .map(|t| (t.uri.clone(), t.png_bytes.clone()))
        .collect();
    let wind_colors_slice: &[[f32; 4]] = if has_colors { &lod0.colors } else { &[] };
    let (studio4_json, studio4_summary) = studio4::build_asset_studio4_payload(
        asset,
        &lod0.positions,
        &triangles,
        &corner_uvs,
        &triangle_materials,
        wind_colors_slice,
        &owned_materials,
        &owned_textures,
        world,
        force_clip_audit,
    );

    if let Some(skel) = skeleton {
        root.insert("skeleton".to_owned(), skel);
    }
    if !embedded_textures.is_empty() {
        root.insert(
            "embedded_textures".to_owned(),
            Value::Array(embedded_textures),
        );
    }
    if let Some(s4) = studio4_json {
        root.insert("studio4".to_owned(), s4);
    }

    let snapshot_json = serde_json::to_string(&Value::Object(root)).map_err(|e| {
        format!(
            "failed to serialize preview snapshot for '{}': {e}",
            asset.name
        )
    })?;
    let summary = PreviewAssetSummary {
        index: view_index,
        name: asset.name.clone(),
        vertices: lod0.positions.len(),
        triangles: triangles.len(),
        lods: asset.lods.len(),
        colliders: asset.colliders.len(),
        textures: asset.textures.len(),
        has_skin: asset.skin.as_ref().is_some_and(|s| !s.bones.is_empty()),
        has_colors,
        has_wind_weights: studio4_summary.has_wind_weights,
        ragdoll_capsules: asset.skin.as_ref().map_or(0, |s| s.ragdoll_capsules.len()),
        sockets: asset.skin.as_ref().map_or(0, |s| s.sockets.len()),
        navmesh_polys: studio4_summary.navmesh_polys,
        navmesh_off_mesh_links: studio4_summary.navmesh_off_mesh_links,
        clipping_penetrating_vertices: studio4_summary.clipping_penetrating_vertices,
        trim_sheet_bleed_triangles: studio4_summary.trim_sheet_bleed_triangles,
        readability_score_pct: studio4_summary
            .readability_score
            .map(|s| s.round().clamp(0.0, 100.0) as u8),
        splatmap_uri: studio4_summary.splatmap_uri,
        lod_summaries,
        socket_summaries,
    };
    Ok((summary, snapshot_json))
}

fn quat_trs_matrix_col_major(t: [f32; 3], q: [f32; 4], s: [f32; 3]) -> [f32; 16] {
    let len = (f64::from(q[0]).powi(2)
        + f64::from(q[1]).powi(2)
        + f64::from(q[2]).powi(2)
        + f64::from(q[3]).powi(2))
    .sqrt();
    let (x, y, z, w) = if len.is_finite() && len > 1e-12 {
        (
            f64::from(q[0]) / len,
            f64::from(q[1]) / len,
            f64::from(q[2]) / len,
            f64::from(q[3]) / len,
        )
    } else {
        (0.0, 0.0, 0.0, 1.0)
    };
    let r00 = 1.0 - 2.0 * (y * y + z * z);
    let r01 = 2.0 * (x * y - z * w);
    let r02 = 2.0 * (x * z + y * w);
    let r10 = 2.0 * (x * y + z * w);
    let r11 = 1.0 - 2.0 * (x * x + z * z);
    let r12 = 2.0 * (y * z - x * w);
    let r20 = 2.0 * (x * z - y * w);
    let r21 = 2.0 * (y * z + x * w);
    let r22 = 1.0 - 2.0 * (x * x + y * y);
    let sx = f64::from(s[0]);
    let sy = f64::from(s[1]);
    let sz = f64::from(s[2]);
    [
        (r00 * sx) as f32,
        (r10 * sx) as f32,
        (r20 * sx) as f32,
        0.0,
        (r01 * sy) as f32,
        (r11 * sy) as f32,
        (r21 * sy) as f32,
        0.0,
        (r02 * sz) as f32,
        (r12 * sz) as f32,
        (r22 * sz) as f32,
        0.0,
        t[0],
        t[1],
        t[2],
        1.0,
    ]
}

fn instance_matrix_col_major(inst: &PackSceneInstance) -> [f32; 16] {
    if inst.matrix.iter().all(|&v| v == 0.0) {
        quat_trs_matrix_col_major(inst.translation, inst.rotation_quat, inst.scale)
    } else {
        inst.matrix
    }
}

fn transform_point_col_major(m: &[f32; 16], p: [f32; 3]) -> [f32; 3] {
    let px = f64::from(p[0]);
    let py = f64::from(p[1]);
    let pz = f64::from(p[2]);
    [
        (f64::from(m[0]) * px + f64::from(m[4]) * py + f64::from(m[8]) * pz + f64::from(m[12]))
            as f32,
        (f64::from(m[1]) * px + f64::from(m[5]) * py + f64::from(m[9]) * pz + f64::from(m[13]))
            as f32,
        (f64::from(m[2]) * px + f64::from(m[6]) * py + f64::from(m[10]) * pz + f64::from(m[14]))
            as f32,
    ]
}

fn normal_matrix_col_major(m: &[f32; 16]) -> ([[f64; 3]; 3], f64) {
    let c0 = [f64::from(m[0]), f64::from(m[1]), f64::from(m[2])];
    let c1 = [f64::from(m[4]), f64::from(m[5]), f64::from(m[6])];
    let c2 = [f64::from(m[8]), f64::from(m[9]), f64::from(m[10])];
    let cross3 = |a: [f64; 3], b: [f64; 3]| {
        [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ]
    };
    let n0 = cross3(c1, c2);
    let n1 = cross3(c2, c0);
    let n2 = cross3(c0, c1);
    let det = c0[0] * n0[0] + c0[1] * n0[1] + c0[2] * n0[2];
    let sign = if det < 0.0 { -1.0 } else { 1.0 };
    (
        [
            [n0[0] * sign, n0[1] * sign, n0[2] * sign],
            [n1[0] * sign, n1[1] * sign, n1[2] * sign],
            [n2[0] * sign, n2[1] * sign, n2[2] * sign],
        ],
        det,
    )
}

fn transform_normal(cols: &[[f64; 3]; 3], n: [f32; 3]) -> [f32; 3] {
    let nx = f64::from(n[0]);
    let ny = f64::from(n[1]);
    let nz = f64::from(n[2]);
    let x = cols[0][0] * nx + cols[1][0] * ny + cols[2][0] * nz;
    let y = cols[0][1] * nx + cols[1][1] * ny + cols[2][1] * nz;
    let z = cols[0][2] * nx + cols[1][2] * ny + cols[2][2] * nz;
    let len = (x * x + y * y + z * z).sqrt();
    if len.is_finite() && len > 1e-12 {
        [(x / len) as f32, (y / len) as f32, (z / len) as f32]
    } else {
        [0.0, 0.0, 1.0]
    }
}

fn rewrite_tex_ref(
    tex: Option<&TextureReference>,
    uri_map: &BTreeMap<String, String>,
) -> Option<TextureReference> {
    tex.map(|t| TextureReference {
        uri: uri_map
            .get(&t.uri)
            .cloned()
            .unwrap_or_else(|| t.uri.clone()),
        tex_coord: t.tex_coord,
    })
}

fn synthesize_scene_snapshot(
    scene: &PackScene,
    assets_by_name: &BTreeMap<&str, &PackAsset>,
    view_index: usize,
    backend_label: &str,
    world: Option<&WorldPhysicsNav>,
) -> std::result::Result<(PreviewAssetSummary, String), String> {
    let view_name = format!("[Scene] {}", scene.name);

    let mut any_uvs = false;
    let mut any_colors = false;
    for inst in &scene.instances {
        if let Some(asset) = assets_by_name.get(inst.prototype.as_str())
            && let Some((_, lod0)) = select_lod0(asset)
        {
            if !lod0.uvs.is_empty() && lod0.uvs.len() == lod0.positions.len() {
                any_uvs = true;
            }
            if !lod0.colors.is_empty() && lod0.colors.len() == lod0.positions.len() {
                any_colors = true;
            }
        }
    }

    let mut combined_textures: BTreeMap<String, (Vec<u8>, &'static str)> = BTreeMap::new();
    let mut proto_tex_maps: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    let mut combined_materials: BTreeMap<u32, Material> = BTreeMap::new();
    let mut proto_slot_map: BTreeMap<(String, u32), u32> = BTreeMap::new();
    let mut next_mat_slot = 0u32;

    let mut positions: Vec<[f32; 3]> = Vec::new();
    let mut vertex_colors: Vec<[f32; 4]> = Vec::new();
    let mut triangles: Vec<[u32; 3]> = Vec::new();
    let mut corner_normals: Vec<[[f32; 3]; 3]> = Vec::new();
    let mut corner_uvs: Vec<[[f32; 2]; 3]> = Vec::new();
    let mut corner_colors: Vec<[[f32; 4]; 3]> = Vec::new();
    let mut triangle_faces: Vec<String> = Vec::new();
    let mut faces: Vec<Value> = Vec::new();
    let mut colliders_json: Vec<Value> = Vec::new();

    for (inst_idx, inst) in scene.instances.iter().enumerate() {
        let Some(&asset) = assets_by_name.get(inst.prototype.as_str()) else {
            continue;
        };
        let Some((_, lod0)) = select_lod0(asset) else {
            continue;
        };

        // Register prototype textures and materials once in deterministic order.
        if !proto_tex_maps.contains_key(&asset.name) {
            let kind_hints = infer_texture_kinds_from_materials(asset.materials.iter());
            let mut uri_map = BTreeMap::new();
            for tex in &asset.textures {
                let kind = kind_hints
                    .get(&tex.uri)
                    .copied()
                    .unwrap_or_else(|| live_server::infer_texture_kind(&tex.uri));
                let target_uri = match combined_textures.get(&tex.uri) {
                    None => {
                        combined_textures.insert(tex.uri.clone(), (tex.png_bytes.clone(), kind));
                        tex.uri.clone()
                    }
                    Some((existing_bytes, _)) if existing_bytes == &tex.png_bytes => {
                        tex.uri.clone()
                    }
                    Some(_) => {
                        let namespaced = format!("{}/{}", asset.name, tex.uri);
                        combined_textures
                            .entry(namespaced.clone())
                            .or_insert_with(|| (tex.png_bytes.clone(), kind));
                        namespaced
                    }
                };
                uri_map.insert(tex.uri.clone(), target_uri);
            }

            let mut local_slot_to_mat: BTreeMap<u32, &Material> = BTreeMap::new();
            for sub in &lod0.submeshes {
                if let Some(mat) = asset.materials.get(sub.material_index as usize) {
                    local_slot_to_mat.entry(sub.material_slot).or_insert(mat);
                }
            }
            for (idx, mat) in asset.materials.iter().enumerate() {
                local_slot_to_mat.entry(idx as u32).or_insert(mat);
            }
            if local_slot_to_mat.is_empty() {
                let slot = next_mat_slot;
                next_mat_slot += 1;
                combined_materials.insert(
                    slot,
                    Material {
                        name: Some(asset.name.clone()),
                        ..Default::default()
                    },
                );
                proto_slot_map.insert((asset.name.clone(), 0), slot);
            } else {
                for (&local_slot, mat) in &local_slot_to_mat {
                    let slot = next_mat_slot;
                    next_mat_slot += 1;
                    let mut cloned = (*mat).clone();
                    cloned.base_color_texture =
                        rewrite_tex_ref(cloned.base_color_texture.as_ref(), &uri_map);
                    cloned.metallic_roughness_texture =
                        rewrite_tex_ref(cloned.metallic_roughness_texture.as_ref(), &uri_map);
                    cloned.normal_texture =
                        rewrite_tex_ref(cloned.normal_texture.as_ref(), &uri_map);
                    cloned.occlusion_texture =
                        rewrite_tex_ref(cloned.occlusion_texture.as_ref(), &uri_map);
                    combined_materials.insert(slot, cloned);
                    proto_slot_map.insert((asset.name.clone(), local_slot), slot);
                }
            }
            proto_tex_maps.insert(asset.name.clone(), uri_map);
        }

        let mat4 = instance_matrix_col_major(inst);
        let (norm_cols, det) = normal_matrix_col_major(&mat4);
        let flip_winding = det < 0.0;

        let Ok(base_vert) = u32::try_from(positions.len()) else {
            return Err(format!(
                "combined scene '{}' vertex count exceeds u32",
                scene.name
            ));
        };
        let has_local_colors = !lod0.colors.is_empty() && lod0.colors.len() == lod0.positions.len();
        for (vi, &p) in lod0.positions.iter().enumerate() {
            positions.push(transform_point_col_major(&mat4, p));
            if any_colors {
                if has_local_colors {
                    vertex_colors.push(lod0.colors[vi]);
                } else {
                    // Static uncolored scene meshes stay pinned (R=0, G=0, B=0, A=1 canopy AO).
                    vertex_colors.push([0.0, 0.0, 0.0, 1.0]);
                }
            }
        }

        let (local_tris, local_norms, local_tri_mats) = extract_triangles_and_normals(lod0);
        let has_local_uvs = !lod0.uvs.is_empty() && lod0.uvs.len() == lod0.positions.len();
        let mut emitted_face_slots: BTreeMap<u32, String> = BTreeMap::new();

        for ((&[a, b, c], norms), local_slot) in local_tris
            .iter()
            .zip(local_norms.iter())
            .zip(local_tri_mats.iter().copied())
        {
            let combined_slot = proto_slot_map
                .get(&(asset.name.clone(), local_slot))
                .copied()
                .or_else(|| proto_slot_map.get(&(asset.name.clone(), 0)).copied())
                .unwrap_or(0);
            let face_id = emitted_face_slots
                .entry(combined_slot)
                .or_insert_with(|| {
                    let fid = format!("inst_{inst_idx}_m_{combined_slot}");
                    faces.push(json!({
                        "id": fid,
                        "instance": inst.name,
                        "part": inst.prototype,
                        "layer": inst.layer,
                        "vertex_count": 3,
                        "hole_count": 0,
                        "material": combined_slot,
                        "quad_diagonal": Value::Null,
                        "shading": "Smooth",
                    }));
                    fid
                })
                .clone();

            let (t_idx, t_norms, corner_order) = if flip_winding {
                (
                    [base_vert + a, base_vert + c, base_vert + b],
                    [
                        transform_normal(&norm_cols, norms[0]),
                        transform_normal(&norm_cols, norms[2]),
                        transform_normal(&norm_cols, norms[1]),
                    ],
                    [a as usize, c as usize, b as usize],
                )
            } else {
                (
                    [base_vert + a, base_vert + b, base_vert + c],
                    [
                        transform_normal(&norm_cols, norms[0]),
                        transform_normal(&norm_cols, norms[1]),
                        transform_normal(&norm_cols, norms[2]),
                    ],
                    [a as usize, b as usize, c as usize],
                )
            };
            triangles.push(t_idx);
            corner_normals.push(t_norms);
            triangle_faces.push(face_id);

            if any_uvs {
                if has_local_uvs {
                    corner_uvs.push([
                        lod0.uvs[corner_order[0]],
                        lod0.uvs[corner_order[1]],
                        lod0.uvs[corner_order[2]],
                    ]);
                } else {
                    corner_uvs.push([[0.0, 0.0]; 3]);
                }
            }
            if any_colors {
                if has_local_colors {
                    corner_colors.push([
                        lod0.colors[corner_order[0]],
                        lod0.colors[corner_order[1]],
                        lod0.colors[corner_order[2]],
                    ]);
                } else {
                    corner_colors.push([[1.0, 1.0, 1.0, 1.0]; 3]);
                }
            }
        }

        for col in &asset.colliders {
            let transformed_pos: Vec<[f32; 3]> = col
                .positions
                .iter()
                .map(|&p| transform_point_col_major(&mat4, p))
                .collect();
            let mut cmin = [f32::INFINITY; 3];
            let mut cmax = [f32::NEG_INFINITY; 3];
            for p in &transformed_pos {
                for k in 0..3 {
                    cmin[k] = cmin[k].min(p[k]);
                    cmax[k] = cmax[k].max(p[k]);
                }
            }
            if transformed_pos.is_empty() {
                cmin = [0.0; 3];
                cmax = [0.0; 3];
            }
            let transformed = PackCollider {
                name: format!("{}/{}", inst.name, col.name),
                kind: col.kind.clone(),
                positions: transformed_pos,
                normals: Vec::new(),
                indices: col.indices.clone(),
                bounds: (cmin, cmax),
            };
            colliders_json.push(pack_collider_to_json(&transformed));
        }
    }

    let edges = collect_unique_edges(&triangles);
    let mut material_properties = Map::new();
    for (&slot, mat) in &combined_materials {
        material_properties.insert(slot.to_string(), material_to_json_props(slot, mat));
    }
    let embedded_textures: Vec<Value> = combined_textures
        .iter()
        .map(|(uri, (png_bytes, kind))| {
            let encoded = BASE64_STANDARD.encode(png_bytes);
            json!({
                "uri": uri,
                "kind": kind,
                "byte_length": png_bytes.len(),
                "data_url": format!("data:image/png;base64,{encoded}"),
            })
        })
        .collect();
    let bounds = live_server::compute_bounds(&positions);

    let mut root = Map::new();
    root.insert("document".to_owned(), json!(view_name));
    root.insert("revision".to_owned(), json!(view_index.to_string()));
    root.insert("backend".to_owned(), json!(backend_label));
    root.insert("positions".to_owned(), json!(positions));
    root.insert("corner_uvs".to_owned(), json!(corner_uvs));
    root.insert("triangles".to_owned(), json!(triangles));
    root.insert("edges".to_owned(), json!(edges));
    root.insert("triangle_faces".to_owned(), json!(triangle_faces));
    root.insert("faces".to_owned(), Value::Array(faces));
    root.insert("edge_count".to_owned(), json!(edges.len()));
    root.insert("corner_normals".to_owned(), json!(corner_normals));
    root.insert("has_vertex_colors".to_owned(), json!(any_colors));
    if any_colors {
        root.insert("colors".to_owned(), json!(vertex_colors));
    }
    root.insert("corner_colors".to_owned(), json!(corner_colors));
    root.insert("bounds".to_owned(), bounds);
    root.insert(
        "viewer".to_owned(),
        json!({
            "selection_mode": "assembly",
            "material_properties": material_properties,
        }),
    );
    root.insert("face_roles".to_owned(), json!({}));
    root.insert("roles".to_owned(), json!([]));
    root.insert("lods".to_owned(), json!([]));
    let collider_count = colliders_json.len();
    root.insert("colliders".to_owned(), Value::Array(colliders_json));
    let scene_textures_raw: BTreeMap<String, Vec<u8>> = combined_textures
        .iter()
        .map(|(uri, (bytes, _))| (uri.clone(), bytes.clone()))
        .collect();
    let (studio4_json, studio4_summary) = studio4::build_scene_studio4_payload(
        &scene.name,
        &positions,
        &triangles,
        &corner_uvs,
        &vertex_colors,
        &scene_textures_raw,
        world,
    );
    if !embedded_textures.is_empty() {
        root.insert(
            "embedded_textures".to_owned(),
            Value::Array(embedded_textures),
        );
    }
    if let Some(s4) = studio4_json {
        root.insert("studio4".to_owned(), s4);
    }

    let snapshot_json = serde_json::to_string(&Value::Object(root)).map_err(|e| {
        format!(
            "failed to serialize scene preview snapshot '{}': {e}",
            scene.name
        )
    })?;
    let summary = PreviewAssetSummary {
        index: view_index,
        name: view_name,
        vertices: positions.len(),
        triangles: triangles.len(),
        lods: 1,
        colliders: collider_count,
        textures: combined_textures.len(),
        has_skin: false,
        has_colors: any_colors,
        has_wind_weights: studio4_summary.has_wind_weights,
        ragdoll_capsules: 0,
        sockets: 0,
        navmesh_polys: studio4_summary.navmesh_polys,
        navmesh_off_mesh_links: studio4_summary.navmesh_off_mesh_links,
        clipping_penetrating_vertices: 0,
        trim_sheet_bleed_triangles: studio4_summary.trim_sheet_bleed_triangles,
        readability_score_pct: None,
        splatmap_uri: studio4_summary.splatmap_uri,
        lod_summaries: Vec::new(),
        socket_summaries: Vec::new(),
    };
    Ok((summary, snapshot_json))
}

/// Convert a decoded [`MoldPack`] into a complete Studio 4.0 [`PreviewPayload`].
pub fn build_preview_payload_from_moldpack(
    pack: &MoldPack,
    format: &str,
    path: &str,
    title: &str,
) -> std::result::Result<PreviewPayload, String> {
    build_preview_payload_from_moldpack_with_world(pack, None, format, path, title, false)
}

/// Convert a decoded [`MoldPack`] plus optional [`WorldPhysicsNav`] extensions into a Studio 4.0
/// [`PreviewPayload`].
pub fn build_preview_payload_from_moldpack_with_world(
    pack: &MoldPack,
    world: Option<&WorldPhysicsNav>,
    format: &str,
    path: &str,
    title: &str,
    force_clip_audit: bool,
) -> std::result::Result<PreviewPayload, String> {
    let mut assets_by_name: BTreeMap<&str, &PackAsset> = BTreeMap::new();
    for asset in &pack.assets {
        assets_by_name.entry(asset.name.as_str()).or_insert(asset);
    }

    let mut view_summaries = Vec::with_capacity(pack.scenes.len() + pack.assets.len());
    let mut asset_snapshots = Vec::with_capacity(pack.scenes.len() + pack.assets.len());

    for scene in &pack.scenes {
        let idx = view_summaries.len();
        let (summary, snap) =
            synthesize_scene_snapshot(scene, &assets_by_name, idx, format, world)?;
        view_summaries.push(summary);
        asset_snapshots.push(snap);
    }

    let mut total_vertices = 0usize;
    let mut total_triangles = 0usize;
    let mut total_textures = 0usize;

    for asset in &pack.assets {
        let idx = view_summaries.len();
        let (summary, snap) = pack_asset_to_snapshot(asset, idx, format, world, force_clip_audit)?;
        total_vertices = total_vertices.saturating_add(summary.vertices);
        total_triangles = total_triangles.saturating_add(summary.triangles);
        total_textures = total_textures.saturating_add(summary.textures);
        view_summaries.push(summary);
        asset_snapshots.push(snap);
    }

    let scenes: Vec<PreviewSceneSummary> = pack
        .scenes
        .iter()
        .map(|s| PreviewSceneSummary {
            name: s.name.clone(),
            instances: s.instances.len(),
        })
        .collect();

    let world_nav_summary = world.filter(|w| !w.is_empty()).map(|w| {
        let nav_polys: usize = w.navmeshes.values().map(|n| n.polys.len()).sum();
        let nav_portals: usize = w.navmeshes.values().map(|n| n.portals.len()).sum();
        let off_mesh_links: usize = w.navmeshes.values().map(|n| n.off_mesh_links.len()).sum();
        let bvh_tris: usize = w.trimesh_bvhs.values().map(|b| b.indices.len()).sum();
        json!({
            "navmesh_count": w.navmeshes.len(),
            "bvh_count": w.trimesh_bvhs.len(),
            "navmesh_polys": nav_polys,
            "navmesh_portals": nav_portals,
            "off_mesh_links": off_mesh_links,
            "bvh_triangles": bvh_tris,
        })
    });

    let manifest_json = serde_json::to_string(&json!({
        "pack_mode": true,
        "title": title,
        "assets": view_summaries,
        "scenes": scenes,
        "world_physics_nav": world_nav_summary,
    }))
    .map_err(|e| format!("failed to serialize /pack.json manifest: {e}"))?;

    let summary_json = serde_json::to_string_pretty(&json!({
        "format": format,
        "path": path,
        "assets": view_summaries,
        "scenes": scenes,
        "total_vertices": total_vertices,
        "total_triangles": total_triangles,
        "total_textures": total_textures,
        "world_physics_nav": world_nav_summary,
    }))
    .map_err(|e| format!("failed to serialize preview summary JSON: {e}"))?;

    Ok(PreviewPayload {
        format: format.to_owned(),
        path: path.to_owned(),
        title: title.to_owned(),
        assets: view_summaries,
        scenes,
        total_vertices,
        total_triangles,
        total_textures,
        manifest_json,
        summary_json,
        asset_snapshots,
    })
}

/// Load a `.moldpack` or `.glb` file from disk and build its Studio 4.0 [`PreviewPayload`].
pub fn build_preview_payload_from_file(path: &Path) -> std::result::Result<PreviewPayload, String> {
    build_preview_payload_from_file_with_options(path, false)
}

/// Load a `.moldpack` or `.glb` file from disk with optional forced clipping heatmap audit.
pub fn build_preview_payload_from_file_with_options(
    path: &Path,
    force_clip_audit: bool,
) -> std::result::Result<PreviewPayload, String> {
    let bytes = std::fs::read(path)
        .map_err(|e| format!("failed to read preview input '{}': {e}", path.display()))?;
    let path_str = path.display().to_string();
    let title = path
        .file_name()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("preview")
        .to_owned();
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .map(str::to_ascii_lowercase);

    if bytes.starts_with(MOLDPAK_MAGIC)
        || (ext.as_deref() == Some("moldpack") && !bytes.starts_with(b"glTF"))
    {
        let (pack, world, _compressed_textures) = MoldPack::from_bytes_with_extensions(&bytes)
            .map_err(|e| format!("failed to decode .moldpack '{}': {e}", path.display()))?;
        let world_ref = (!world.is_empty()).then_some(&world);
        return build_preview_payload_from_moldpack_with_world(
            &pack,
            world_ref,
            "moldpack",
            &path_str,
            &title,
            force_clip_audit,
        );
    }

    if bytes.starts_with(b"glTF") || ext.as_deref() == Some("glb") {
        let options = ImportOptions {
            allow_self_intersections: true,
            ..ImportOptions::default()
        };
        let imported = mesh_model::import::import_glb(&bytes, &options)
            .map_err(|e| format!("failed to import .glb '{}': {e}", path.display()))?;
        let raw_stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("glb_asset");
        let asset_name = sanitize_asset_name(raw_stem);
        let asset = pack_asset_from_mesh(
            &asset_name,
            &imported.mesh,
            &[],
            &[],
            &imported.materials,
            &imported.embedded_textures,
            imported.skin.as_ref(),
        )
        .map_err(|e| format!("failed to pack imported GLB '{}': {e}", path.display()))?;
        let pack = MoldPack {
            assets: vec![asset],
            scenes: Vec::new(),
        };
        return build_preview_payload_from_moldpack_with_world(
            &pack,
            None,
            "glb",
            &path_str,
            &title,
            force_clip_audit,
        );
    }

    Err(format!(
        "unsupported preview file '{}': expected .moldpack (MOLDPAK1) or .glb (glTF 2.0)",
        path.display()
    ))
}

fn try_open_browser(url: &str) {
    #[cfg(target_os = "windows")]
    {
        let _ = std::process::Command::new("cmd")
            .args(["/C", "start", "", url])
            .spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open").arg(url).spawn();
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let _ = std::process::Command::new("xdg-open").arg(url).spawn();
    }
}

pub(crate) fn run_cli(args: impl IntoIterator<Item = String>) -> crate::Result<()> {
    let parsed = parse_preview_args(args)?;
    let payload = build_preview_payload_from_file_with_options(&parsed.path, parsed.clip_audit)?;

    if parsed.dump_summary {
        println!("{}", payload.summary_json);
        return Ok(());
    }

    let server = payload.start_server(&parsed.bind, parsed.port)?;
    let url = server.url();
    {
        let mut out = io::stdout().lock();
        let _ = writeln!(out, "Mold • Studio 4.1 Live Inspector");
        let _ = writeln!(out, "  File:     {} ({})", payload.path, payload.format);
        let _ = writeln!(
            out,
            "  Views:    {} ({} verts, {} tris, {} textures)",
            payload.assets.len(),
            payload.total_vertices,
            payload.total_triangles,
            payload.total_textures
        );
        if !payload.scenes.is_empty() {
            let _ = writeln!(out, "  Scenes:   {}", payload.scenes.len());
        }
        let _ = writeln!(out, "  URL:      {url}");
        let _ = writeln!(out, "Press Enter or Ctrl+C to stop.");
        let _ = out.flush();
    }

    if !parsed.no_open {
        try_open_browser(&url);
    }

    let mut line = String::new();
    let _ = io::stdin().read_line(&mut line);
    drop(server);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use mesh_model::{
        Operation, PolyMesh, Primitive,
        character_skin::{
            AnimationPreset, AutoSkinOptions, MorphPreset, RigPreset, add_or_replace_morph_target,
            auto_bind, preset_bones, procedural_clip, procedural_morph_target,
        },
        game::export::{EmbeddedTextures, Options as ExportOptions, glb as export_glb},
        plan_and_evaluate,
    };
    use std::{io::Read, net::TcpStream, time::Duration};

    fn make_box(size: [f32; 3]) -> PolyMesh {
        let (_, mesh) = plan_and_evaluate(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box { size }),
        )
        .expect("box mesh");
        mesh
    }

    fn make_subdivided_box(size: [f32; 3], segments: u32) -> PolyMesh {
        let base = make_box(size);
        let faces = base.faces.keys().copied().collect();
        let (_, mesh) = plan_and_evaluate(&base, &Operation::SubdivideFaces { faces, segments })
            .expect("subdivided box");
        mesh
    }

    fn make_1x1_png(rgba: [u8; 4]) -> Vec<u8> {
        let mut bytes = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut bytes, 1, 1);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            let mut writer = enc.write_header().expect("png header");
            writer.write_image_data(&rgba).expect("png data");
        }
        bytes
    }

    fn http_get(port: u16, path: &str) -> (String, String) {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect");
        stream
            .set_read_timeout(Some(Duration::from_secs(3)))
            .expect("timeout");
        let req =
            format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n");
        stream.write_all(req.as_bytes()).expect("write");
        let mut buf = Vec::new();
        stream.read_to_end(&mut buf).expect("read");
        let text = String::from_utf8_lossy(&buf).into_owned();
        let (head, body) = text.split_once("\r\n\r\n").expect("http split");
        (
            head.lines().next().unwrap_or("").to_owned(),
            body.to_owned(),
        )
    }

    #[test]
    fn parse_preview_args_accepts_flexible_flag_order_and_defaults() {
        let args = parse_preview_args(vec!["pack.moldpack".into()]).expect("default args");
        assert_eq!(args.path, PathBuf::from("pack.moldpack"));
        assert_eq!(args.bind, "127.0.0.1");
        assert_eq!(args.port, 8765);
        assert!(!args.no_open);
        assert!(!args.dump_summary);
        assert!(!args.clip_audit);

        let args2 = parse_preview_args(vec![
            "--dump-summary".into(),
            "--clip-audit".into(),
            "--port".into(),
            "0".into(),
            "--bind".into(),
            "0.0.0.0".into(),
            "--no-open".into(),
            "model.glb".into(),
        ])
        .expect("full flags");
        assert_eq!(args2.path, PathBuf::from("model.glb"));
        assert_eq!(args2.bind, "0.0.0.0");
        assert_eq!(args2.port, 0);
        assert!(args2.no_open);
        assert!(args2.dump_summary);
        assert!(args2.clip_audit);

        assert!(parse_preview_args(Vec::<String>::new()).is_err());
        assert!(parse_preview_args(vec!["--unknown".into(), "a.glb".into()]).is_err());
        assert!(parse_preview_args(vec!["a.glb".into(), "b.glb".into()]).is_err());
    }

    #[test]
    fn moldpack_preview_payload_synthesizes_scene_and_serves_http() {
        let mut crate_mesh = make_box([1.0, 1.0, 1.0]);
        for (&fid, face) in &crate_mesh.faces {
            crate_mesh
                .game_attributes
                .colors
                .insert(fid, vec![[0.8, 0.4, 0.2, 1.0]; face.vertices.len()]);
        }
        let mut mats = BTreeMap::new();
        mats.insert(
            0,
            Material {
                name: Some("crate_wood".to_owned()),
                base_color: [0.7, 0.5, 0.3, 1.0],
                metallic: 0.0,
                roughness: 0.75,
                base_color_texture: Some(TextureReference {
                    uri: "crate_albedo.png".to_owned(),
                    tex_coord: 0,
                }),
                ..Default::default()
            },
        );
        let mut textures = EmbeddedTextures::new();
        textures.insert(
            "crate_albedo.png".to_owned(),
            make_1x1_png([200, 140, 80, 255]),
        );
        let collider = make_box([1.02, 1.02, 1.02]);
        let crate_asset = pack_asset_from_mesh(
            "crate",
            &crate_mesh,
            &[(1, make_box([1.0, 1.0, 1.0]), 0.01, 1.5)],
            &[(
                "UCX_crate_00".to_owned(),
                "convex_hull".to_owned(),
                collider,
            )],
            &mats,
            &textures,
            None,
        )
        .expect("pack crate");

        let pillar_mesh = make_subdivided_box([0.5, 0.5, 2.0], 2);
        let bones = preset_bones(&pillar_mesh, RigPreset::SpineChain, Some(3)).expect("bones");
        let mut skin = auto_bind(&pillar_mesh, 1, bones, &AutoSkinOptions::default())
            .expect("bind")
            .definition;
        let morph =
            procedural_morph_target(&pillar_mesh, MorphPreset::SquashStretch, "stretch", 0.15)
                .expect("morph");
        add_or_replace_morph_target(&pillar_mesh, 1, &mut skin, morph).expect("add morph");
        let clip = procedural_clip(&skin, AnimationPreset::IdleBreathe, 1.0, 0.5, Some("idle"))
            .expect("clip");
        skin.clips.push(clip);
        let pillar_asset = pack_asset_from_mesh(
            "pillar",
            &pillar_mesh,
            &[],
            &[],
            &BTreeMap::new(),
            &EmbeddedTextures::new(),
            Some(&skin),
        )
        .expect("pack pillar");

        let pack = MoldPack {
            assets: vec![crate_asset, pillar_asset],
            scenes: vec![PackScene {
                name: "courtyard".to_owned(),
                bounds: ([-2.0, -2.0, -1.0], [5.0, 2.0, 2.0]),
                instances: vec![
                    PackSceneInstance {
                        name: "crate_01".to_owned(),
                        prototype: "crate".to_owned(),
                        layer: "props".to_owned(),
                        translation: [0.0, 0.0, 0.0],
                        rotation_quat: [0.0, 0.0, 0.0, 1.0],
                        scale: [1.0, 1.0, 1.0],
                        matrix: quat_trs_matrix_col_major(
                            [0.0, 0.0, 0.0],
                            [0.0, 0.0, 0.0, 1.0],
                            [1.0, 1.0, 1.0],
                        ),
                    },
                    PackSceneInstance {
                        name: "pillar_01".to_owned(),
                        prototype: "pillar".to_owned(),
                        layer: "arch".to_owned(),
                        translation: [3.0, 0.0, 0.0],
                        rotation_quat: [0.0, 0.0, 0.0, 1.0],
                        scale: [1.0, 1.0, 1.0],
                        matrix: quat_trs_matrix_col_major(
                            [3.0, 0.0, 0.0],
                            [0.0, 0.0, 0.0, 1.0],
                            [1.0, 1.0, 1.0],
                        ),
                    },
                ],
            }],
        };

        let tmp =
            std::env::temp_dir().join(format!("mold-preview-test-{}.moldpack", std::process::id()));
        std::fs::write(&tmp, pack.to_bytes().expect("encode pack")).expect("write pack");
        let payload = build_preview_payload_from_file(&tmp).expect("build payload");
        let _ = std::fs::remove_file(&tmp);

        assert_eq!(payload.format, "moldpack");
        assert_eq!(payload.assets.len(), 3);
        assert_eq!(payload.assets[0].name, "[Scene] courtyard");
        assert_eq!(payload.assets[1].name, "crate");
        assert!(payload.assets[1].has_colors);
        assert_eq!(payload.assets[1].lods, 2);
        assert_eq!(payload.assets[1].colliders, 1);
        assert_eq!(payload.assets[1].textures, 1);
        assert_eq!(payload.assets[2].name, "pillar");
        assert!(payload.assets[2].has_skin);
        assert_eq!(payload.scenes.len(), 1);
        assert_eq!(payload.scenes[0].instances, 2);

        let server = payload.start_server("127.0.0.1", 0).expect("start server");
        let port = server.port();
        let (st_pack, body_pack) = http_get(port, "/pack.json");
        assert!(st_pack.contains("200 OK"));
        let manifest: Value = serde_json::from_str(&body_pack).expect("manifest json");
        assert_eq!(manifest["pack_mode"], json!(true));
        assert_eq!(manifest["assets"].as_array().unwrap().len(), 3);

        let (st_a0, body_a0) = http_get(port, "/pack/asset/0.json");
        assert!(st_a0.contains("200 OK"));
        let snap0: Value = serde_json::from_str(&body_a0).expect("scene snap");
        assert_eq!(snap0["viewer"]["selection_mode"], json!("assembly"));
        let expected_scene_tris = payload.assets[1].triangles + payload.assets[2].triangles;
        assert_eq!(
            snap0["triangles"].as_array().unwrap().len(),
            expected_scene_tris
        );

        let (st_a2, body_a2) = http_get(port, "/pack/asset/2.json");
        assert!(st_a2.contains("200 OK"));
        let snap2: Value = serde_json::from_str(&body_a2).expect("pillar snap");
        assert!(snap2["skeleton"]["bone_count"].as_u64().unwrap() > 0);
        assert_eq!(snap2["skeleton"]["clip_count"], json!(1));
        assert_eq!(snap2["skeleton"]["morph_target_count"], json!(1));
        assert_eq!(payload.assets[2].ragdoll_capsules, 0);
        assert_eq!(payload.assets[2].sockets, 0);
        assert_eq!(snap2["skeleton"]["ragdoll_capsules"], json!([]));
        assert_eq!(snap2["skeleton"]["sockets"], json!([]));
    }

    #[test]
    fn extended_skinned_moldpack_preview_exposes_ragdoll_and_sockets() {
        use mesh_model::{
            character_skin::{RagdollOptions, fit_ragdoll_capsules},
            moldpack::{
                MOLDPAK_FLAG_EXTENDED_SKIN, MOLDPAK_FLAG_INDEXED, PackRagdollCapsule, PackSocket,
            },
        };

        let mesh = make_subdivided_box([0.5, 0.5, 2.0], 2);
        let bones = preset_bones(&mesh, RigPreset::SpineChain, Some(3)).expect("bones");
        let skin = auto_bind(&mesh, 1, bones, &AutoSkinOptions::default())
            .expect("bind")
            .definition;
        let ragdoll = fit_ragdoll_capsules(&mesh, &skin, &RagdollOptions::default())
            .expect("fit ragdoll capsules");
        assert_eq!(ragdoll.capsules.len(), skin.bones.len());

        let mut asset = pack_asset_from_mesh(
            "hero_rig",
            &mesh,
            &[],
            &[],
            &BTreeMap::new(),
            &EmbeddedTextures::new(),
            Some(&skin),
        )
        .expect("pack hero_rig");

        let expected_capsules: Vec<PackRagdollCapsule> = ragdoll
            .capsules
            .iter()
            .map(PackRagdollCapsule::from_bone_capsule)
            .collect();
        let expected_sockets = vec![
            PackSocket {
                name: "head_crown".to_owned(),
                bone_index: 2,
                bone_name: skin.bones[2].name.clone(),
                local_translation: [0.0, 0.0, 0.25],
                local_rotation_quat: [0.0, 0.0, 0.0, 1.0],
            },
            PackSocket {
                name: "waist_holster".to_owned(),
                bone_index: 0,
                bone_name: skin.bones[0].name.clone(),
                local_translation: [0.22, -0.05, 0.1],
                local_rotation_quat: [0.0, 0.0, 0.707_106_77, 0.707_106_77],
            },
        ];

        let pack_skin = asset.skin.as_mut().expect("packed skin");
        pack_skin.ragdoll_capsules = expected_capsules.clone();
        pack_skin.sockets = expected_sockets.clone();

        let pack = MoldPack {
            assets: vec![asset],
            scenes: Vec::new(),
        };
        let bytes = pack.to_bytes().expect("encode extended moldpack");
        let header = MoldPack::inspect_header(&bytes).expect("inspect header");
        assert_eq!(
            header.flags,
            MOLDPAK_FLAG_INDEXED | MOLDPAK_FLAG_EXTENDED_SKIN
        );

        let tmp = std::env::temp_dir().join(format!(
            "mold-preview-extended-skin-test-{}.moldpack",
            std::process::id()
        ));
        std::fs::write(&tmp, &bytes).expect("write extended moldpack");
        let payload = build_preview_payload_from_file(&tmp).expect("load extended preview payload");
        let _ = std::fs::remove_file(&tmp);

        assert_eq!(payload.format, "moldpack");
        assert_eq!(payload.assets.len(), 1);
        let summary = &payload.assets[0];
        assert!(summary.has_skin);
        assert_eq!(summary.ragdoll_capsules, expected_capsules.len());
        assert_eq!(summary.sockets, expected_sockets.len());
        assert!(summary.ragdoll_capsules > 0);
        assert!(summary.sockets > 0);

        let manifest: Value = serde_json::from_str(&payload.manifest_json).expect("manifest json");
        assert_eq!(
            manifest["assets"][0]["ragdoll_capsules"],
            json!(expected_capsules.len())
        );
        assert_eq!(
            manifest["assets"][0]["sockets"],
            json!(expected_sockets.len())
        );
        let summary_json: Value =
            serde_json::from_str(&payload.summary_json).expect("summary json");
        assert_eq!(
            summary_json["assets"][0]["ragdoll_capsules"],
            json!(expected_capsules.len())
        );
        assert_eq!(
            summary_json["assets"][0]["sockets"],
            json!(expected_sockets.len())
        );

        let snap: Value =
            serde_json::from_str(&payload.asset_snapshots[0]).expect("parse extended snapshot");
        let bones_json = snap["skeleton"]["bones"].as_array().expect("bones array");
        assert_eq!(bones_json.len(), skin.bones.len());
        for bone in bones_json {
            let mat = bone["rest_world_matrix"]
                .as_array()
                .expect("rest_world_matrix array");
            assert_eq!(mat.len(), 16);
        }

        let caps_json = snap["skeleton"]["ragdoll_capsules"]
            .as_array()
            .expect("ragdoll_capsules array");
        assert_eq!(caps_json.len(), expected_capsules.len());
        for (actual, exp) in caps_json.iter().zip(&expected_capsules) {
            assert_eq!(actual["bone_index"], json!(exp.bone_index));
            assert_eq!(actual["bone_name"], json!(exp.bone_name));
            assert_eq!(actual["parent_bone"], json!(exp.parent_bone));
            assert_eq!(actual["has_joint_limit"], json!(exp.has_joint_limit));
            for k in 0..3 {
                assert!(
                    (actual["start"][k].as_f64().unwrap() - f64::from(exp.start[k])).abs() < 1e-5
                );
                assert!((actual["end"][k].as_f64().unwrap() - f64::from(exp.end[k])).abs() < 1e-5);
            }
            assert!((actual["radius"].as_f64().unwrap() - f64::from(exp.radius)).abs() < 1e-5);
            assert!((actual["mass_kg"].as_f64().unwrap() - f64::from(exp.mass_kg)).abs() < 1e-5);
            assert!(
                (actual["swing_x_rad"].as_f64().unwrap() - f64::from(exp.swing_x_rad)).abs() < 1e-5
            );
            assert!(
                (actual["swing_y_rad"].as_f64().unwrap() - f64::from(exp.swing_y_rad)).abs() < 1e-5
            );
            assert!(
                (actual["twist_min_rad"].as_f64().unwrap() - f64::from(exp.twist_min_rad)).abs()
                    < 1e-5
            );
            assert!(
                (actual["twist_max_rad"].as_f64().unwrap() - f64::from(exp.twist_max_rad)).abs()
                    < 1e-5
            );
            assert!((actual["damping"].as_f64().unwrap() - f64::from(exp.damping)).abs() < 1e-5);
        }

        let socks_json = snap["skeleton"]["sockets"]
            .as_array()
            .expect("sockets array");
        assert_eq!(socks_json.len(), expected_sockets.len());
        for (actual, exp) in socks_json.iter().zip(&expected_sockets) {
            assert_eq!(actual["name"], json!(exp.name));
            assert_eq!(actual["bone_index"], json!(exp.bone_index));
            assert_eq!(actual["bone_name"], json!(exp.bone_name));
            for k in 0..3 {
                assert!(
                    (actual["local_translation"][k].as_f64().unwrap()
                        - f64::from(exp.local_translation[k]))
                    .abs()
                        < 1e-5
                );
            }
            for k in 0..4 {
                assert!(
                    (actual["local_rotation_quat"][k].as_f64().unwrap()
                        - f64::from(exp.local_rotation_quat[k]))
                    .abs()
                        < 1e-5
                );
            }
        }
    }

    #[test]
    fn glb_preview_payload_builds_cleanly() {
        let mesh = make_box([1.5, 1.0, 0.5]);
        let glb_bytes = export_glb(&mesh, &ExportOptions::default()).expect("export glb");
        let tmp =
            std::env::temp_dir().join(format!("mold-preview-glb-test-{}.glb", std::process::id()));
        std::fs::write(&tmp, glb_bytes).expect("write glb");
        let payload = build_preview_payload_from_file(&tmp).expect("glb preview payload");
        let _ = std::fs::remove_file(&tmp);

        assert_eq!(payload.format, "glb");
        assert_eq!(payload.assets.len(), 1);
        assert_eq!(payload.assets[0].triangles, 12);
        assert!(payload.total_vertices > 0);
        let summary: Value = serde_json::from_str(&payload.summary_json).expect("summary json");
        assert_eq!(summary["format"], json!("glb"));
        assert_eq!(summary["total_triangles"], json!(12));
    }

    #[test]
    fn preview_studio4_navmesh_overlay_from_compiled_ribstone_reach_moldpack() {
        let compiled = mesh_world::compile_zone(&mesh_world::ZoneManifest::ribstone_reach_sample())
            .expect("compile ribstone_reach_sample");
        let tmp = std::env::temp_dir().join(format!(
            "mold-preview-studio4-zone-{}.moldpack",
            std::process::id()
        ));
        std::fs::write(&tmp, &compiled.pack_bytes).expect("write zone moldpack");
        let payload = build_preview_payload_from_file(&tmp).expect("build zone preview payload");
        let _ = std::fs::remove_file(&tmp);

        assert!(
            !payload.scenes.is_empty(),
            "compiled zone should have scene"
        );
        let scene_snap: Value =
            serde_json::from_str(&payload.asset_snapshots[0]).expect("scene snapshot json");
        let nav = &scene_snap["studio4"]["navmesh_overlay"];
        assert!(
            nav.is_object(),
            "navmesh_overlay must be present on zone scene"
        );
        assert!(
            nav["poly_count"].as_u64().unwrap_or(0) > 0,
            "navmesh must report walkable polys"
        );
        assert!(
            !nav["walkable_triangles"].as_array().unwrap().is_empty(),
            "navmesh must emit triangulated walkable fills"
        );
        assert!(
            !nav["boundary_edges"].as_array().unwrap().is_empty(),
            "navmesh must emit boundary outlines"
        );
        assert!(
            nav["off_mesh_link_count"].as_u64().unwrap_or(0) >= 1,
            "ribstone_reach_sample must include off-mesh links"
        );
        let first_arc = nav["off_mesh_links"][0]["arc"]
            .as_array()
            .expect("off-mesh link arc");
        assert!(
            first_arc.len() >= 10,
            "off-mesh link arc should be smoothly sampled"
        );
        assert!(
            nav["bvh_triangles"].as_u64().unwrap_or(0) > 0,
            "TrimeshBvh triangles should be reported"
        );
        assert!(
            !nav["sightlines"].as_array().unwrap().is_empty(),
            "BVH sightline rays should be sampled"
        );

        let summary: Value = serde_json::from_str(&payload.summary_json).expect("summary json");
        assert!(
            summary["world_physics_nav"]["navmesh_polys"]
                .as_u64()
                .unwrap_or(0)
                > 0
        );
        assert!(payload.assets[0].navmesh_polys > 0);
        assert!(payload.assets[0].navmesh_off_mesh_links >= 1);
    }

    #[test]
    fn preview_studio4_trim_sheet_inspector_zero_bleed_and_bleed_detection() {
        let spec = mesh_world::TrimSheetSpec::medieval_stone_kit();
        let base_wall = make_subdivided_box([4.0, 0.5, 3.0], 2);
        let assignments = mesh_world::auto_assign_architectural_bands(&base_wall, &spec);
        let (wall, _) =
            mesh_world::unwrap_to_trim_sheet(&base_wall, &spec, &assignments, "ashlar_wall")
                .expect("unwrap_to_trim_sheet");

        let clean_asset = pack_asset_from_mesh(
            "clean_wall",
            &wall,
            &[],
            &[],
            &BTreeMap::new(),
            &EmbeddedTextures::new(),
            None,
        )
        .expect("pack clean wall");
        let clean_pack = MoldPack {
            assets: vec![clean_asset],
            scenes: Vec::new(),
        };
        let clean_payload =
            build_preview_payload_from_moldpack(&clean_pack, "moldpack", "clean.moldpack", "clean")
                .expect("clean payload");
        let clean_snap: Value =
            serde_json::from_str(&clean_payload.asset_snapshots[0]).expect("clean snap");
        let clean_trim = &clean_snap["studio4"]["trim_sheet_inspector"];
        assert_eq!(clean_trim["bleed_triangles"], json!(0));
        assert_eq!(clean_trim["passed"], json!(true));
        assert!(
            clean_trim["mean_texels_per_meter"].as_f64().unwrap_or(0.0) > 0.0,
            "expected positive texel density"
        );
        let bands = clean_trim["triangle_bands"].as_array().unwrap();
        assert!(!bands.is_empty());
        assert!(
            bands.iter().all(|b| b.as_i64().unwrap_or(-1) >= 0),
            "clean trim piece should have zero -1 bleed markers"
        );

        // Now create a bleeding mesh whose UVs cross multiple trim bands.
        let mut bleeding_wall = wall.clone();
        if let Some(face) = bleeding_wall.faces.values_mut().next() {
            face.corner_uvs = vec![[0.0, 0.05], [1.0, 0.50], [1.0, 0.95], [0.0, 0.95]]
                .into_iter()
                .take(face.vertices.len())
                .collect();
        }
        let bleed_asset = pack_asset_from_mesh(
            "bleed_wall",
            &bleeding_wall,
            &[],
            &[],
            &BTreeMap::new(),
            &EmbeddedTextures::new(),
            None,
        )
        .expect("pack bleed wall");
        let bleed_pack = MoldPack {
            assets: vec![bleed_asset],
            scenes: Vec::new(),
        };
        let bleed_payload =
            build_preview_payload_from_moldpack(&bleed_pack, "moldpack", "bleed.moldpack", "bleed")
                .expect("bleed payload");
        let bleed_snap: Value =
            serde_json::from_str(&bleed_payload.asset_snapshots[0]).expect("bleed snap");
        let bleed_trim = &bleed_snap["studio4"]["trim_sheet_inspector"];
        assert!(
            bleed_trim["bleed_triangles"].as_u64().unwrap_or(0) > 0,
            "cross-band UVs must flag V-bleed triangles"
        );
        assert_eq!(bleed_trim["passed"], json!(false));
        assert!(
            bleed_trim["triangle_bands"]
                .as_array()
                .unwrap()
                .iter()
                .any(|b| b.as_i64() == Some(-1))
        );
        assert!(bleed_payload.assets[0].trim_sheet_bleed_triangles > 0);
    }

    #[test]
    fn preview_studio4_readability_hud_populates_scores_and_warnings() {
        let mesh = make_subdivided_box([0.6, 0.4, 1.8], 2);
        let mut mats = BTreeMap::new();
        mats.insert(
            0,
            Material {
                name: Some("hero_armor".to_owned()),
                base_color: [0.55, 0.58, 0.64, 1.0],
                metallic: 0.7,
                roughness: 0.35,
                ..Default::default()
            },
        );
        let asset = pack_asset_from_mesh(
            "hero_prop",
            &mesh,
            &[],
            &[],
            &mats,
            &EmbeddedTextures::new(),
            None,
        )
        .expect("pack hero");
        let pack = MoldPack {
            assets: vec![asset],
            scenes: Vec::new(),
        };
        let payload = build_preview_payload_from_moldpack(&pack, "moldpack", "hero.moldpack", "h")
            .expect("hero payload");
        let snap: Value = serde_json::from_str(&payload.asset_snapshots[0]).expect("hero snap");
        let hud = &snap["studio4"]["readability_hud"];
        assert!(hud.is_object(), "readability_hud must be present");
        let score = hud["overall_readability_score"].as_f64().expect("score");
        assert!(
            (0.0..=100.0).contains(&score),
            "readability score {score} must be in 0..=100"
        );
        assert_eq!(hud["camera_distance"], json!(12.0));
        assert!(hud["mean_silhouette_coverage"].as_f64().unwrap_or(0.0) > 0.0);
        assert!(hud["warnings"].is_array());
        assert!(payload.assets[0].readability_score_pct.is_some());
    }

    #[test]
    fn preview_studio4_clipping_heatmap_flags_intersecting_garment() {
        // 1. Direct rigged body + intersecting garment test via `audit_pose_clipping`.
        let body = make_subdivided_box([0.40, 0.30, 1.20], 2);
        let bones = preset_bones(&body, RigPreset::SpineChain, Some(3)).expect("body bones");
        let body_skin = auto_bind(&body, 1, bones.clone(), &AutoSkinOptions::default())
            .expect("body skin")
            .definition;

        // Garment box deliberately slightly narrower in X so its sides penetrate inside `body`.
        let garment = make_subdivided_box([0.32, 0.36, 0.60], 2);
        let garment_skin = auto_bind(&garment, 1, bones, &AutoSkinOptions::default())
            .expect("garment skin")
            .definition;

        let heatmap = studio4::build_clipping_heatmap_from_meshes(
            &body,
            &body_skin,
            &garment,
            &garment_skin,
            &[],
            &mesh_model::game::PoseClippingOptions::default(),
        )
        .expect("clipping heatmap from meshes");
        assert_eq!(heatmap["passed"], json!(false));
        assert!(
            heatmap["penetrating_vertices"].as_u64().unwrap_or(0) > 0,
            "intersecting garment must report penetrating vertices"
        );
        assert!(
            heatmap["worst_penetration_depth"].as_f64().unwrap_or(0.0) > 0.01,
            "worst penetration depth should reflect inward poke-through"
        );
        let heat_arr = heatmap["vertex_heat"].as_array().expect("vertex_heat");
        assert_eq!(heat_arr.len(), garment.vertices.len());
        assert!(
            heat_arr.iter().any(|v| v.as_f64().unwrap_or(0.0) > 0.5),
            "at least one penetrating vertex must have elevated heat"
        );

        // 2. Combined two-submesh PackAsset test via `build_preview_payload_from_moldpack_with_world`
        //    (merges packed body + intersecting garment LOD0 into two distinct material slots,
        //    matching imported GLB / layered equipment pack assets).
        let body_asset = pack_asset_from_mesh(
            "body",
            &body,
            &[],
            &[],
            &BTreeMap::new(),
            &EmbeddedTextures::new(),
            None,
        )
        .expect("pack body");
        let garm_asset = pack_asset_from_mesh(
            "tunic",
            &garment,
            &[],
            &[],
            &BTreeMap::new(),
            &EmbeddedTextures::new(),
            None,
        )
        .expect("pack garment");
        let b_lod = &body_asset.lods[0];
        let g_lod = &garm_asset.lods[0];
        let v_base = b_lod.positions.len() as u32;
        let mut positions = b_lod.positions.clone();
        positions.extend_from_slice(&g_lod.positions);
        let mut normals = b_lod.normals.clone();
        normals.extend_from_slice(&g_lod.normals);
        let mut uvs = b_lod.uvs.clone();
        uvs.extend_from_slice(&g_lod.uvs);
        let mut tangents = b_lod.tangents.clone();
        tangents.extend_from_slice(&g_lod.tangents);
        let mut indices = b_lod.indices.clone();
        let g_idx_offset = indices.len() as u32;
        indices.extend(g_lod.indices.iter().map(|&i| i + v_base));
        let layered_lod = PackMesh {
            name: "layered_hero_lod0".to_owned(),
            lod_level: 0,
            max_distance_error: 0.0,
            max_normal_error_deg: 0.0,
            bounds: b_lod.bounds,
            positions,
            normals,
            uvs,
            colors: Vec::new(),
            tangents,
            indices,
            submeshes: vec![
                mold_runtime::PackSubMesh {
                    material_index: 0,
                    material_slot: 0,
                    index_offset: 0,
                    index_count: b_lod.indices.len() as u32,
                },
                mold_runtime::PackSubMesh {
                    material_index: 1,
                    material_slot: 1,
                    index_offset: g_idx_offset,
                    index_count: g_lod.indices.len() as u32,
                },
            ],
        };
        let layered_asset = PackAsset {
            name: "layered_hero".to_owned(),
            lods: vec![layered_lod],
            colliders: Vec::new(),
            materials: vec![
                Material {
                    name: Some("body".to_owned()),
                    ..Default::default()
                },
                Material {
                    name: Some("tunic".to_owned()),
                    ..Default::default()
                },
            ],
            textures: Vec::new(),
            skin: None,
        };
        let pack = MoldPack {
            assets: vec![layered_asset],
            scenes: Vec::new(),
        };
        let payload = build_preview_payload_from_moldpack_with_world(
            &pack,
            None,
            "moldpack",
            "layered.moldpack",
            "layered",
            true,
        )
        .expect("layered payload");
        let snap: Value = serde_json::from_str(&payload.asset_snapshots[0]).expect("layered snap");
        let clip_json = &snap["studio4"]["clipping_heatmap"];
        assert_eq!(clip_json["passed"], json!(false));
        assert!(clip_json["penetrating_vertices"].as_u64().unwrap_or(0) > 0);
        assert!(clip_json["worst_penetration_depth"].as_f64().unwrap_or(0.0) > 0.01);
        assert!(payload.assets[0].clipping_penetrating_vertices > 0);
    }

    #[test]
    fn preview_studio4_viewer_html_contains_all_toggles_and_balanced_syntax() {
        let html = include_str!("../assets/viewer.html");
        // Verify all 4 Studio 4.0 toggles, HUD containers, and JS API hooks.
        for token in [
            r#"id="navmesh-toggle""#,
            "NavMesh &amp; Links",
            r#"id="clip-heat-toggle""#,
            "Clipping Heatmap",
            r#"id="trim-uv-toggle""#,
            "Trim-Sheet UV",
            r#"id="readability-toggle""#,
            "Gameplay Readability",
            r#"id="readability-hud""#,
            r#"id="clipping-hud""#,
            r#"id="trim-sheet-hud""#,
            r#"id="navmesh-hud""#,
            "setNavMeshVisible",
            "setClipHeatVisible",
            "setTrimUvVisible",
            "setReadabilityVisible",
            // Studio 4.1 Lookdev Viewport tokens:
            r#"id="wind-toggle""#,
            r#"id="wind-strength""#,
            r#"id="splatmap-mode""#,
            "Splat: Grass (R)",
            "Splat: Dirt (G)",
            "Splat: Cliff (B)",
            "Splat: Road (A)",
            r#"id="splatmap-hud""#,
            r#"id="lod-pills""#,
            r#"id="socket-labels-layer""#,
            "setWindSway",
            "setSplatmapMode",
            "updateSocketLabels",
            "uniform sampler2D uSplatmapTex;",
            "layout(location = 9) in vec4 aWind;",
            "uWindStrength",
            // Studio 3.0 invariants preserved:
            "uniform sampler2D uBoneTex;",
            "gl.RGBA32F",
            "const MAX_SKIN_BONES = 1024;",
            "['Draw calls'",
            "['Est. GPU VRAM'",
        ] {
            assert!(
                html.contains(token),
                "viewer.html missing expected Studio 4.0/3.0 token: {token}"
            );
        }
        assert!(
            !html.contains("uBoneMats[64]"),
            "viewer.html must not reintroduce legacy uBoneMats[64]"
        );

        // Verify script tag balance and JS brace/paren/bracket balance.
        let open_scripts = html.matches("<script").count();
        let close_scripts = html.matches("</script>").count();
        assert_eq!(
            open_scripts, close_scripts,
            "unbalanced <script> tags in viewer.html"
        );
        let js_start = html.rfind("<script>").expect("main inline <script> tag") + "<script>".len();
        let js_end = html[js_start..]
            .find("</script>")
            .expect("closing </script> tag")
            + js_start;
        let js = &html[js_start..js_end];

        let bytes = js.as_bytes();
        let mut i = 0usize;
        let mut braces = 0i32;
        let mut parens = 0i32;
        let mut brackets = 0i32;
        while i < bytes.len() {
            let b = bytes[i];
            // Single-line comment
            if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
                i += 2;
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
                continue;
            }
            // Block comment
            if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
                i += 2;
                while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                    i += 1;
                }
                i += 2;
                continue;
            }
            // String or template literal (simple balanced skip)
            if b == b'\'' || b == b'"' || b == b'`' {
                let quote = b;
                i += 1;
                while i < bytes.len() {
                    if bytes[i] == b'\\' {
                        i += 2;
                        continue;
                    }
                    if bytes[i] == quote {
                        i += 1;
                        break;
                    }
                    i += 1;
                }
                continue;
            }
            match b {
                b'{' => braces += 1,
                b'}' => braces -= 1,
                b'(' => parens += 1,
                b')' => parens -= 1,
                b'[' => brackets += 1,
                b']' => brackets -= 1,
                _ => {}
            }
            assert!(
                braces >= 0 && parens >= 0 && brackets >= 0,
                "negative delimiter balance at JS offset {i}"
            );
            i += 1;
        }
        assert_eq!(braces, 0, "unbalanced curly braces in viewer.html JS");
        assert_eq!(parens, 0, "unbalanced parentheses in viewer.html JS");
        assert_eq!(brackets, 0, "unbalanced square brackets in viewer.html JS");
    }

    #[test]
    fn preview_studio41_exports_wind_colors_multi_lod_impostor_sockets_and_splatmap() {
        use mesh_model::moldpack::PackSocket;

        // 1. Multi-LOD (LOD0 + LOD1 + LOD2 Impostor) wind-weighted foliage asset.
        let mut foliage_lod0 = make_box([1.0, 1.0, 2.0]);
        for (&fid, face) in &foliage_lod0.faces {
            foliage_lod0
                .game_attributes
                .colors
                .insert(fid, vec![[0.65, 0.45, 0.30, 0.85]; face.vertices.len()]);
        }
        let mut foliage_lod1 = make_box([0.9, 0.9, 1.9]);
        for (&fid, face) in &foliage_lod1.faces {
            foliage_lod1
                .game_attributes
                .colors
                .insert(fid, vec![[0.55, 0.35, 0.25, 0.90]; face.vertices.len()]);
        }
        let mut foliage_lod2_impostor = make_box([0.8, 0.05, 1.8]);
        for (&fid, face) in &foliage_lod2_impostor.faces {
            foliage_lod2_impostor
                .game_attributes
                .colors
                .insert(fid, vec![[0.40, 0.20, 0.15, 0.95]; face.vertices.len()]);
        }
        let mut foliage_asset = pack_asset_from_mesh(
            "botanical_pine",
            &foliage_lod0,
            &[
                (1, foliage_lod1, 0.04, 4.0),
                (2, foliage_lod2_impostor, 0.12, 12.0),
            ],
            &[],
            &BTreeMap::new(),
            &EmbeddedTextures::new(),
            None,
        )
        .expect("pack multi-LOD foliage");
        foliage_asset.lods[2].name = "botanical_pine_impostor".to_owned();

        // 2. Terrain chunk asset with a 2x2 4-channel RGBA8 splatmap (`R=grass, G=dirt, B=cliff, A=road`).
        let terrain_mesh = make_box([10.0, 10.0, 0.5]);
        let mut splat_png = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut splat_png, 2, 2);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            let mut writer = enc.write_header().expect("splat png header");
            // 1 pixel dominant Grass (R), 1 Dirt (G), 1 Cliff (B), 1 Road (A)
            writer
                .write_image_data(&[255, 0, 0, 0, 0, 255, 0, 0, 0, 0, 255, 0, 0, 0, 0, 255])
                .expect("splat png pixels");
        }
        let mut terrain_textures = EmbeddedTextures::new();
        terrain_textures.insert("ribstone_terrain_splatmap.png".to_owned(), splat_png);
        let terrain_asset = pack_asset_from_mesh(
            "ribstone_terrain_chunk_0",
            &terrain_mesh,
            &[],
            &[],
            &BTreeMap::new(),
            &terrain_textures,
            None,
        )
        .expect("pack splatmap terrain");

        // 3. Skinned asset with named PackSockets (`hand_r`, `weapon_grip`, `head`).
        let hero_mesh = make_subdivided_box([0.5, 0.5, 1.8], 2);
        let bones = preset_bones(&hero_mesh, RigPreset::SpineChain, Some(3)).expect("bones");
        let skin = auto_bind(&hero_mesh, 1, bones, &AutoSkinOptions::default())
            .expect("bind")
            .definition;
        let mut hero_asset = pack_asset_from_mesh(
            "hero_sockets",
            &hero_mesh,
            &[],
            &[],
            &BTreeMap::new(),
            &EmbeddedTextures::new(),
            Some(&skin),
        )
        .expect("pack hero sockets");
        hero_asset.skin.as_mut().expect("skin").sockets = vec![
            PackSocket {
                name: "hand_r".to_owned(),
                bone_index: 1,
                bone_name: skin.bones[1].name.clone(),
                local_translation: [0.35, 0.0, 0.10],
                local_rotation_quat: [0.0, 0.0, 0.0, 1.0],
            },
            PackSocket {
                name: "weapon_grip".to_owned(),
                bone_index: 1,
                bone_name: skin.bones[1].name.clone(),
                local_translation: [0.40, 0.05, 0.12],
                local_rotation_quat: [0.0, 0.0, 0.0, 1.0],
            },
            PackSocket {
                name: "head".to_owned(),
                bone_index: 2,
                bone_name: skin.bones[2].name.clone(),
                local_translation: [0.0, 0.0, 0.25],
                local_rotation_quat: [0.0, 0.0, 0.0, 1.0],
            },
        ];

        // 4. Combined zone scene instancing both static terrain and wind-weighted foliage.
        let pack = MoldPack {
            assets: vec![foliage_asset, terrain_asset, hero_asset],
            scenes: vec![PackScene {
                name: "living_grove".to_owned(),
                bounds: ([-6.0, -6.0, -1.0], [6.0, 6.0, 4.0]),
                instances: vec![
                    PackSceneInstance {
                        name: "terrain_0".to_owned(),
                        prototype: "ribstone_terrain_chunk_0".to_owned(),
                        layer: "terrain".to_owned(),
                        translation: [0.0, 0.0, 0.0],
                        rotation_quat: [0.0, 0.0, 0.0, 1.0],
                        scale: [1.0, 1.0, 1.0],
                        matrix: quat_trs_matrix_col_major(
                            [0.0, 0.0, 0.0],
                            [0.0, 0.0, 0.0, 1.0],
                            [1.0, 1.0, 1.0],
                        ),
                    },
                    PackSceneInstance {
                        name: "pine_0".to_owned(),
                        prototype: "botanical_pine".to_owned(),
                        layer: "foliage".to_owned(),
                        translation: [2.0, 1.0, 0.25],
                        rotation_quat: [0.0, 0.0, 0.0, 1.0],
                        scale: [1.0, 1.0, 1.0],
                        matrix: quat_trs_matrix_col_major(
                            [2.0, 1.0, 0.25],
                            [0.0, 0.0, 0.0, 1.0],
                            [1.0, 1.0, 1.0],
                        ),
                    },
                ],
            }],
        };

        let bytes = pack.to_bytes().expect("encode Studio 4.1 pack");
        let tmp = std::env::temp_dir().join(format!(
            "mold-preview-studio41-test-{}.moldpack",
            std::process::id()
        ));
        std::fs::write(&tmp, &bytes).expect("write test moldpack");
        let payload = build_preview_payload_from_file(&tmp).expect("build Studio 4.1 payload");
        let _ = std::fs::remove_file(&tmp);

        // View 0: Synthesized scene (has BOTH splatmap and wind weights, with static terrain pinned).
        let scene_summary = &payload.assets[0];
        assert_eq!(scene_summary.name, "[Scene] living_grove");
        assert!(scene_summary.has_wind_weights);
        assert_eq!(
            scene_summary.splatmap_uri.as_deref(),
            Some("ribstone_terrain_splatmap.png")
        );
        let scene_snap: Value =
            serde_json::from_str(&payload.asset_snapshots[0]).expect("scene snap");
        let scene_colors = scene_snap["colors"]
            .as_array()
            .expect("scene per-vertex colors");
        assert_eq!(
            scene_colors.len(),
            scene_snap["positions"].as_array().unwrap().len()
        );
        // Terrain vertices are emitted first and must stay pinned (R=0, G=0, A=1).
        assert_eq!(scene_colors[0][0].as_f64().unwrap(), 0.0);
        assert_eq!(scene_colors[0][3].as_f64().unwrap(), 1.0);
        // Foliage vertices retain non-zero wind sway.
        assert!(
            scene_colors
                .iter()
                .any(|c| c[0].as_f64().unwrap_or(0.0) > 0.5)
        );
        let scene_splat = &scene_snap["studio4"]["splatmap"];
        assert_eq!(scene_splat["uri"], json!("ribstone_terrain_splatmap.png"));
        assert_eq!(scene_splat["width"], json!(2));
        assert_eq!(scene_splat["height"], json!(2));
        assert_eq!(scene_splat["channels"].as_array().unwrap().len(), 4);
        assert!(
            scene_snap["embedded_textures"]
                .as_array()
                .unwrap()
                .iter()
                .any(|t| t["uri"] == json!("ribstone_terrain_splatmap.png")
                    && t["kind"] == json!("splatmap"))
        );

        // View 1: Multi-LOD foliage asset (LOD0 + LOD1 + LOD2 Impostor + per-vertex wind colors).
        let foliage_summary = &payload.assets[1];
        assert_eq!(foliage_summary.name, "botanical_pine");
        assert!(foliage_summary.has_colors);
        assert!(foliage_summary.has_wind_weights);
        assert_eq!(foliage_summary.lods, 3);
        assert_eq!(foliage_summary.lod_summaries.len(), 3);
        assert_eq!(foliage_summary.lod_summaries[0].level, 0);
        assert!(!foliage_summary.lod_summaries[0].is_impostor);
        assert_eq!(foliage_summary.lod_summaries[1].level, 1);
        assert_eq!(foliage_summary.lod_summaries[2].level, 2);
        assert!(foliage_summary.lod_summaries[2].is_impostor);
        let foliage_snap: Value =
            serde_json::from_str(&payload.asset_snapshots[1]).expect("foliage snap");
        assert_eq!(
            foliage_snap["colors"].as_array().unwrap().len(),
            foliage_snap["positions"].as_array().unwrap().len()
        );
        let lods_arr = foliage_snap["lods"].as_array().expect("lods array");
        assert_eq!(lods_arr.len(), 2);
        assert_eq!(lods_arr[0]["level"], json!(1));
        assert_eq!(lods_arr[0]["has_vertex_colors"], json!(true));
        assert!(lods_arr[0]["colors"].is_array());
        assert_eq!(lods_arr[1]["level"], json!(2));
        assert_eq!(lods_arr[1]["is_impostor"], json!(true));
        assert!(
            foliage_snap["studio4"]["wind_sway"]["max_trunk_sway"]
                .as_f64()
                .unwrap()
                > 0.6
        );

        // View 2: Terrain chunk asset detects splatmap channels cleanly (25% each on 2x2 test PNG).
        let terrain_summary = &payload.assets[2];
        assert_eq!(
            terrain_summary.splatmap_uri.as_deref(),
            Some("ribstone_terrain_splatmap.png")
        );
        let terrain_snap: Value =
            serde_json::from_str(&payload.asset_snapshots[2]).expect("terrain snap");
        let chs = terrain_snap["studio4"]["splatmap"]["channels"]
            .as_array()
            .expect("splatmap channels");
        assert_eq!(chs[0]["id"], json!("grass"));
        assert_eq!(chs[1]["id"], json!("dirt"));
        assert_eq!(chs[2]["id"], json!("cliff"));
        assert_eq!(chs[3]["id"], json!("road"));
        for ch in chs {
            assert!((ch["dominant_pct"].as_f64().unwrap() - 25.0).abs() < 1e-3);
        }

        // View 3: Skinned asset exports socket summaries & 3D world_position coordinates.
        let hero_summary = &payload.assets[3];
        assert_eq!(hero_summary.sockets, 3);
        assert_eq!(hero_summary.socket_summaries.len(), 3);
        let names: Vec<&str> = hero_summary
            .socket_summaries
            .iter()
            .map(|s| s.name.as_str())
            .collect();
        assert_eq!(names, vec!["hand_r", "weapon_grip", "head"]);
        let hero_snap: Value =
            serde_json::from_str(&payload.asset_snapshots[3]).expect("hero snap");
        for sock in hero_snap["skeleton"]["sockets"].as_array().unwrap() {
            let wp = sock["world_position"]
                .as_array()
                .expect("socket world_position");
            assert_eq!(wp.len(), 3);
            assert!(wp.iter().all(|v| v.as_f64().is_some_and(f64::is_finite)));
        }
        assert_eq!(hero_snap["sockets"].as_array().unwrap().len(), 3);
    }
}
