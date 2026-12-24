//! Zero-dependency embedded HTTP/1.1 + Server-Sent Events (SSE) live viewport server.
use crate::Result;
use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64_STANDARD};
use mesh_document::{EntityRef, Selection};
use mesh_model::{
    PolyMesh, VertexId,
    assembly::Frame,
    character_skin,
    moldpack::{PackRagdollCapsule, PackSocket},
};
use serde_json::{Map, Value, json};
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    io::{self, Read, Write},
    net::{SocketAddr, TcpListener, TcpStream},
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
    time::Duration,
};

const VIEWER_HTML: &str = include_str!("../../assets/viewer.html");
const MESH_DATA_TAG: &str =
    r#"<script type="application/json" id="mesh-data">__MESH_SNAPSHOT__</script>"#;
const MAX_REQUEST_BYTES: usize = 16 * 1024;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(5);
const SSE_KEEPALIVE_INTERVAL: Duration = Duration::from_secs(15);
const ACCEPT_POLL_INTERVAL: Duration = Duration::from_millis(20);
const MAX_HISTORY_ENTRIES: usize = 64;
const MAX_HISTORY_BYTES: usize = 64 * 1024 * 1024;
const DATA_PNG_PREFIX: &str = "data:image/png;base64,";
const DEFAULT_PACK_MANIFEST: &str = r#"{"pack_mode":false,"title":"","assets":[],"scenes":[]}"#;

const PACK_BAR_CSS: &str = concat!(
    "#pack-bar{display:inline-flex;align-items:center;gap:8px;min-width:0;max-width:56vw}",
    "#pack-bar[hidden]{display:none}",
    "#pack-bar .pack-label{font:600 11px/1 ui-monospace,SFMono-Regular,monospace;color:#7dd3fc;letter-spacing:.04em;text-transform:uppercase;white-space:nowrap;overflow:hidden;text-overflow:ellipsis;max-width:140px}",
    "#pack-asset-select{min-height:30px;padding:4px 26px 4px 10px;max-width:340px;font-size:12px;border-color:#4c627a;background:#202a36;color:#eaf4ff}",
    "#pack-bar .pack-nav{min-height:30px;padding:4px 8px;font-size:11px;line-height:1}",
    "#pack-meta{font:11px/1 ui-monospace,SFMono-Regular,monospace;color:var(--muted);white-space:nowrap}",
    "@media(max-width:700px){#pack-bar{max-width:65vw}#pack-bar .pack-label,#pack-meta{display:none}#pack-asset-select{max-width:200px}}",
);

const PACK_BAR_HTML: &str = concat!(
    r#"<div id="pack-bar" hidden>"#,
    r#"<span class="pack-label" id="pack-title">Pack</span>"#,
    r#"<button type="button" class="pack-nav" id="pack-prev" title="Previous asset">‹</button>"#,
    r#"<select id="pack-asset-select" aria-label="Pack asset selector"></select>"#,
    r#"<button type="button" class="pack-nav" id="pack-next" title="Next asset">›</button>"#,
    r#"<span id="pack-meta"></span>"#,
    r#"</div>"#,
);

const PACK_BOOT_SCRIPT: &str = r#"<script>
(function() {
    'use strict';
    const packBar = document.getElementById('pack-bar');
    const packTitleEl = document.getElementById('pack-title');
    const packSelect = document.getElementById('pack-asset-select');
    const packPrev = document.getElementById('pack-prev');
    const packNext = document.getElementById('pack-next');
    const packMeta = document.getElementById('pack-meta');
    if (!packBar || !packSelect) return;

    let packAssets = [];
    let packTitle = 'MoldPack';
    let packScenesCount = 0;
    let currentAssetIdx = 0;
    let loadSeq = 0;

    function formatAssetOption(asset) {
        const parts = [];
        if (asset.triangles != null) parts.push(`${asset.triangles} tris`);
        if (asset.lods > 1) parts.push(`${asset.lods} LODs`);
        if (asset.colliders > 0) parts.push(`${asset.colliders} col`);
        if (asset.textures > 0) parts.push(`${asset.textures} tex`);
        if (asset.has_skin) parts.push('skin');
        if (asset.ragdoll_capsules > 0) parts.push(`${asset.ragdoll_capsules} ragdoll`);
        if (asset.sockets > 0) parts.push(`${asset.sockets} sock`);
        if (asset.has_colors) parts.push('vcol');
        const label = String(asset.name || `Asset ${asset.index}`);
        return parts.length ? `${label} (${parts.join(' · ')})` : label;
    }

    function updatePackHeader(idx) {
        const asset = packAssets[idx];
        const total = packAssets.length;
        if (packPrev) packPrev.disabled = total <= 1;
        if (packNext) packNext.disabled = total <= 1;
        if (packMeta) {
            const parts = [`${idx + 1}/${total}`];
            if (packScenesCount > 0) {
                parts.push(`${packScenesCount} scene${packScenesCount === 1 ? '' : 's'}`);
            }
            packMeta.textContent = parts.join(' · ');
        }
        const badge = document.getElementById('revision');
        if (badge && asset) {
            badge.textContent = String(asset.name);
        }
    }

    async function loadPackAsset(idx) {
        const numeric = Number(idx);
        if (!Number.isInteger(numeric) || numeric < 0 || numeric >= packAssets.length) return;
        const seq = ++loadSeq;
        currentAssetIdx = numeric;
        packSelect.value = String(numeric);
        updatePackHeader(numeric);
        try {
            const resp = await fetch(`/pack/asset/${numeric}.json?tex=url`, { cache: 'no-store' });
            if (!resp.ok) throw new Error(`HTTP ${resp.status}`);
            const data = await resp.json();
            if (seq !== loadSeq) return;
            const errEl = document.getElementById('error');
            if (errEl) errEl.textContent = '';
            if (window.meshViewer) {
                if (window.meshViewer.setAnimPlaying) window.meshViewer.setAnimPlaying(false);
                if (window.meshViewer.resetMorphs) window.meshViewer.resetMorphs();
                window.meshViewer.setLod(0);
                window.meshViewer.loadSnapshot(data, { preserveCamera: false });
                window.meshViewer.frameScene();
            }
            updatePackHeader(numeric);
        } catch (err) {
            const errEl = document.getElementById('error');
            if (errEl) errEl.textContent = `Failed to load pack asset #${numeric}: ${err.message || err}`;
        }
    }

    packSelect.addEventListener('change', () => {
        loadPackAsset(Number(packSelect.value));
    });
    if (packPrev) {
        packPrev.addEventListener('click', () => {
            if (packAssets.length <= 1) return;
            loadPackAsset((currentAssetIdx + packAssets.length - 1) % packAssets.length);
        });
    }
    if (packNext) {
        packNext.addEventListener('click', () => {
            if (packAssets.length <= 1) return;
            loadPackAsset((currentAssetIdx + 1) % packAssets.length);
        });
    }

    async function initPackMode() {
        try {
            const resp = await fetch('/pack.json', { cache: 'no-store' });
            if (!resp.ok) return;
            const manifest = await resp.json();
            if (!manifest || manifest.pack_mode !== true) {
                packBar.hidden = true;
                return;
            }
            packTitle = typeof manifest.title === 'string' && manifest.title.length
                ? manifest.title : 'MoldPack';
            packAssets = Array.isArray(manifest.assets) ? manifest.assets : [];
            packScenesCount = Array.isArray(manifest.scenes) ? manifest.scenes.length : 0;
            if (packTitleEl) {
                packTitleEl.textContent = packTitle;
                packTitleEl.title = packTitle;
            }
            document.title = `${packTitle} — Mold • Studio`;
            packSelect.replaceChildren();
            for (const asset of packAssets) {
                const opt = document.createElement('option');
                opt.value = String(asset.index);
                opt.textContent = formatAssetOption(asset);
                packSelect.append(opt);
            }
            packBar.hidden = false;
            const execNote = document.getElementById('execution-note');
            if (execNote) {
                execNote.textContent = `Mold • Studio 3.0 Pack Inspector — ${packTitle} (${packAssets.length} view${packAssets.length === 1 ? '' : 's'}).`;
            }
            if (packAssets.length > 0) {
                currentAssetIdx = 0;
                packSelect.value = '0';
                updatePackHeader(0);
            }
            if (window.meshViewer) {
                window.meshViewer.loadPackAsset = loadPackAsset;
            }
        } catch (_) {}
    }

    initPackMode();
})();
</script>"#;

struct RevisionRecord {
    seq: u64,
    revision: u64,
    vertices: usize,
    faces: usize,
    lod_count: usize,
    collider_count: usize,
    material_count: usize,
    skin_bone_count: usize,
    skin_clip_count: usize,
    embedded_texture_count: usize,
    snapshot_json: String,
    texture_hashes: Vec<String>,
}

pub(crate) struct SnapshotMeta {
    pub(crate) document_id: String,
    pub(crate) revision: u64,
    pub(crate) vertices: usize,
    pub(crate) faces: usize,
    pub(crate) lod_count: usize,
    pub(crate) collider_count: usize,
    pub(crate) material_count: usize,
    pub(crate) skin_bone_count: usize,
    pub(crate) skin_clip_count: usize,
    pub(crate) embedded_texture_count: usize,
}

pub(crate) struct SessionAssetCounts {
    pub(crate) lod_count: usize,
    pub(crate) collider_count: usize,
    pub(crate) material_count: usize,
    pub(crate) skin_bone_count: usize,
    pub(crate) skin_clip_count: usize,
    pub(crate) embedded_texture_count: usize,
}

struct LiveState {
    seq: u64,
    revision: u64,
    document_id: String,
    vertices: usize,
    faces: usize,
    lod_count: usize,
    collider_count: usize,
    material_count: usize,
    skin_bone_count: usize,
    skin_clip_count: usize,
    embedded_texture_count: usize,
    history: VecDeque<RevisionRecord>,
    /// Content-addressed FNV-1a64 raw PNG texture store shared across revisions (`/tex/{hash}.png`).
    textures: BTreeMap<String, Vec<u8>>,
    pack_mode: bool,
    pack_manifest_json: String,
    pack_assets: Vec<String>,
    pack_texture_hashes: BTreeSet<String>,
    max_history_entries: usize,
    max_history_bytes: usize,
}

fn fnv1a64_hex(bytes: &[u8]) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{hash:016x}")
}

fn is_valid_tex_hash(hash: &str) -> bool {
    hash.len() == 16
        && hash
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn query_wants_tex_urls(raw_target: &str) -> bool {
    let Some((_, query)) = raw_target.split_once('?') else {
        return false;
    };
    query.split('&').any(|pair| pair == "tex=url")
}

fn rehydrate_snapshot_textures(compact_json: &str, textures: &BTreeMap<String, Vec<u8>>) -> String {
    if !compact_json.contains("\"/tex/") {
        return compact_json.to_owned();
    }
    let Ok(mut val) = serde_json::from_str::<Value>(compact_json) else {
        return compact_json.to_owned();
    };
    let mut changed = false;
    if let Some(arr) = val
        .get_mut("embedded_textures")
        .and_then(Value::as_array_mut)
    {
        for entry in arr {
            let Some(obj) = entry.as_object_mut() else {
                continue;
            };
            if obj.contains_key("data_url") {
                continue;
            }
            let Some(hash) = obj.get("hash").and_then(Value::as_str).map(str::to_owned) else {
                continue;
            };
            if let Some(png_bytes) = textures.get(&hash) {
                let encoded = BASE64_STANDARD.encode(png_bytes);
                obj.insert(
                    "data_url".to_owned(),
                    Value::String(format!("{DATA_PNG_PREFIX}{encoded}")),
                );
                changed = true;
            }
        }
    }
    if changed {
        serde_json::to_string(&val).unwrap_or_else(|_| compact_json.to_owned())
    } else {
        compact_json.to_owned()
    }
}

impl LiveState {
    fn latest_snapshot_json(&self) -> &str {
        self.history
            .back()
            .map(|rec| rec.snapshot_json.as_str())
            .unwrap_or("")
    }

    fn history_json_bytes(&self) -> usize {
        self.history.iter().map(|rec| rec.snapshot_json.len()).sum()
    }

    fn texture_store_bytes(&self) -> usize {
        self.textures.values().map(Vec::len).sum()
    }

    fn retained_history_bytes(&self) -> usize {
        self.history_json_bytes() + self.texture_store_bytes()
    }

    fn intern_snapshot_textures(&mut self, raw_json: String) -> (String, Vec<String>) {
        if !raw_json.contains(DATA_PNG_PREFIX) {
            return (raw_json, Vec::new());
        }
        let Ok(mut val) = serde_json::from_str::<Value>(&raw_json) else {
            return (raw_json, Vec::new());
        };
        let mut hashes = Vec::new();
        let mut changed = false;
        if let Some(arr) = val
            .get_mut("embedded_textures")
            .and_then(Value::as_array_mut)
        {
            for entry in arr {
                let Some(obj) = entry.as_object_mut() else {
                    continue;
                };
                let Some(encoded) = obj
                    .get("data_url")
                    .and_then(Value::as_str)
                    .and_then(|s| s.strip_prefix(DATA_PNG_PREFIX))
                    .map(str::to_owned)
                else {
                    continue;
                };
                let Ok(png_bytes) = BASE64_STANDARD.decode(&encoded) else {
                    continue;
                };
                let hash = fnv1a64_hex(&png_bytes);
                self.textures.entry(hash.clone()).or_insert(png_bytes);
                obj.remove("data_url");
                obj.insert("hash".to_owned(), Value::String(hash.clone()));
                obj.insert("url".to_owned(), Value::String(format!("/tex/{hash}.png")));
                hashes.push(hash);
                changed = true;
            }
        }
        if !changed {
            return (raw_json, Vec::new());
        }
        let compact = serde_json::to_string(&val).unwrap_or(raw_json);
        (compact, hashes)
    }

    fn gc_unreferenced_textures(&mut self) {
        if self.textures.is_empty() {
            return;
        }
        let mut referenced: BTreeSet<&str> = self
            .pack_texture_hashes
            .iter()
            .map(String::as_str)
            .collect();
        for rec in &self.history {
            for hash in &rec.texture_hashes {
                referenced.insert(hash.as_str());
            }
        }
        self.textures.retain(|k, _| referenced.contains(k.as_str()));
    }

    fn evict_history_over_budget(&mut self) {
        let mut evicted_any = false;
        while self.history.len() > 1
            && (self.history.len() > self.max_history_entries
                || self.retained_history_bytes() > self.max_history_bytes)
        {
            self.history.pop_front();
            evicted_any = true;
            self.gc_unreferenced_textures();
        }
        if evicted_any {
            self.gc_unreferenced_textures();
        }
    }
}

pub struct LiveServer {
    addr: SocketAddr,
    state: Arc<(Mutex<LiveState>, Condvar)>,
    shutdown: Arc<AtomicBool>,
    accept_thread: Option<JoinHandle<()>>,
}

pub type LiveViewportServer = LiveServer;

fn empty_snapshot_value(document: &str, revision: u64, backend: &str) -> Value {
    json!({
        "document": document,
        "revision": revision.to_string(),
        "backend": backend,
        "positions": [],
        "corner_uvs": [],
        "triangles": [],
        "edges": [],
        "triangle_faces": [],
        "faces": [],
        "edge_count": 0,
        "corner_normals": [],
        "has_vertex_colors": false,
        "corner_colors": [],
    })
}

pub(crate) fn empty_snapshot_json(document: &str, revision: u64, backend: &str) -> String {
    let snapshot = empty_snapshot_value(document, revision, backend);
    serde_json::to_string(&snapshot).unwrap_or_else(|_| "{}".to_owned())
}

pub(crate) fn compute_bounds(positions: &[[f32; 3]]) -> Value {
    if positions.is_empty() {
        return json!({
            "min": [0.0_f32, 0.0, 0.0],
            "max": [0.0_f32, 0.0, 0.0],
            "size": [0.0_f32, 0.0, 0.0],
        });
    }
    let mut min = [f32::INFINITY; 3];
    let mut max = [f32::NEG_INFINITY; 3];
    for p in positions {
        min[0] = min[0].min(p[0]);
        min[1] = min[1].min(p[1]);
        min[2] = min[2].min(p[2]);
        max[0] = max[0].max(p[0]);
        max[1] = max[1].max(p[1]);
        max[2] = max[2].max(p[2]);
    }
    let size = [max[0] - min[0], max[1] - min[1], max[2] - min[2]];
    json!({
        "min": min,
        "max": max,
        "size": size,
    })
}

fn build_base_snapshot(
    mesh: &PolyMesh,
    document: &str,
    revision: u64,
    backend: &str,
) -> Result<(Value, Value, Vec<VertexId>)> {
    if mesh.vertices.is_empty() || mesh.faces.is_empty() {
        return Ok((
            empty_snapshot_value(document, revision, backend),
            compute_bounds(&[]),
            Vec::new(),
        ));
    }
    let (tri, normals) = mesh_model::shading::triangulate_with_corner_normals(mesh)?;
    let bounds = compute_bounds(&tri.mesh.positions);
    let slots = tri
        .vertex_ids
        .iter()
        .enumerate()
        .map(|(i, &id)| (id, i))
        .collect::<BTreeMap<_, _>>();
    let edges = mesh
        .edges
        .values()
        .map(|edge| edge.vertices.map(|id| slots[&id]))
        .collect::<Vec<_>>();
    let has_vertex_colors = !mesh.game_attributes.colors.is_empty();
    let corner_colors: Vec<[[f32; 4]; 3]> = if has_vertex_colors {
        tri.mesh
            .triangles
            .iter()
            .zip(&tri.triangle_faces)
            .map(|(tri_verts, face_id)| {
                let Some(face) = mesh.faces.get(face_id) else {
                    return [[1.0, 1.0, 1.0, 1.0]; 3];
                };
                let Some(face_colors) = mesh.game_attributes.colors.get(face_id) else {
                    return [[1.0, 1.0, 1.0, 1.0]; 3];
                };
                tri_verts.map(|v_idx| {
                    let Some(&vid) = tri.vertex_ids.get(v_idx as usize) else {
                        return [1.0, 1.0, 1.0, 1.0];
                    };
                    face.vertices
                        .iter()
                        .position(|&v| v == vid)
                        .and_then(|corner| face_colors.get(corner).copied())
                        .unwrap_or([1.0, 1.0, 1.0, 1.0])
                })
            })
            .collect()
    } else {
        Vec::new()
    };
    let snapshot = json!({
        "document": document,
        "revision": revision.to_string(),
        "backend": backend,
        "positions": tri.mesh.positions,
        "corner_uvs": tri.mesh.corner_uvs,
        "triangles": tri.mesh.triangles,
        "edges": edges,
        "triangle_faces": tri
            .triangle_faces
            .iter()
            .map(|f| f.0.to_string())
            .collect::<Vec<_>>(),
        "faces": mesh
            .faces
            .iter()
            .map(|(id, f)| {
                json!({
                    "id": id.0.to_string(),
                    "vertex_count": f.vertices.len(),
                    "hole_count": f.hole_starts.len(),
                    "material": f.material,
                    "quad_diagonal": f.quad_diagonal,
                    "shading": f.shading,
                })
            })
            .collect::<Vec<_>>(),
        "edge_count": mesh.edges.len(),
        "corner_normals": normals,
        "has_vertex_colors": has_vertex_colors,
        "corner_colors": corner_colors,
    });
    Ok((snapshot, bounds, tri.vertex_ids))
}

#[allow(dead_code)]
pub(crate) fn build_snapshot_json(
    mesh: &PolyMesh,
    document: &str,
    revision: u64,
    backend: &str,
) -> Result<String> {
    let (snapshot, _, _) = build_base_snapshot(mesh, document, revision, backend)?;
    Ok(serde_json::to_string(&snapshot)?)
}

fn build_viewer_materials(session: &crate::Session) -> Value {
    let mut material_properties = Map::new();
    for (&slot, mat) in &session.materials {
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
        material_properties.insert(slot.to_string(), Value::Object(props));
    }
    json!({
        "material_properties": material_properties,
    })
}

fn collect_role_map(
    mesh: &PolyMesh,
    outputs: &BTreeMap<String, Selection>,
    selections: &BTreeMap<String, Selection>,
) -> (BTreeMap<String, Vec<String>>, Vec<Value>) {
    let mut merged: BTreeMap<String, BTreeSet<EntityRef>> = BTreeMap::new();
    for (name, sel) in outputs.iter().chain(selections.iter()) {
        let tag = if name.starts_with('$') {
            name.clone()
        } else {
            format!("${name}")
        };
        let entry = merged.entry(tag).or_default();
        for &entity in &sel.entities {
            let exists = match entity {
                EntityRef::Face(fid) => mesh.faces.contains_key(&fid),
                EntityRef::Edge(eid) => mesh.edges.contains_key(&eid),
                EntityRef::Vertex(vid) => mesh.vertices.contains_key(&vid),
            };
            if exists {
                entry.insert(entity);
            }
        }
    }

    let mut face_roles_sets: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut roles = Vec::new();
    for (tag, entities) in merged {
        if entities.is_empty() {
            continue;
        }
        let mut has_face = false;
        let mut has_edge = false;
        let mut has_vertex = false;
        let mut face_ids = Vec::new();
        for entity in &entities {
            match *entity {
                EntityRef::Face(fid) => {
                    has_face = true;
                    let fid_str = fid.0.to_string();
                    face_ids.push(fid_str.clone());
                    face_roles_sets
                        .entry(fid_str)
                        .or_default()
                        .insert(tag.clone());
                }
                EntityRef::Edge(_) => has_edge = true,
                EntityRef::Vertex(_) => has_vertex = true,
            }
        }
        let kind = match (has_face, has_edge, has_vertex) {
            (true, false, false) => "face",
            (false, true, false) => "edge",
            (false, false, true) => "vertex",
            _ => "mixed",
        };
        roles.push(json!({
            "name": tag,
            "kind": kind,
            "count": entities.len(),
            "face_ids": face_ids,
        }));
    }

    let face_roles = face_roles_sets
        .into_iter()
        .map(|(fid, tags)| (fid, tags.into_iter().collect()))
        .collect();
    (face_roles, roles)
}

fn build_roles(
    session: &crate::Session,
    mesh: &PolyMesh,
) -> (BTreeMap<String, Vec<String>>, Vec<Value>) {
    match session.session_mode() {
        "ordinary" => {
            let content = session.document.content();
            collect_role_map(mesh, &content.outputs, &content.selections)
        }
        "precise" => match &session.precise {
            Some(precise) => {
                let content = precise.content();
                collect_role_map(mesh, &content.outputs, &content.selections)
            }
            None => (BTreeMap::new(), Vec::new()),
        },
        _ => (BTreeMap::new(), Vec::new()),
    }
}

fn build_lods(session: &crate::Session) -> Result<Vec<Value>> {
    if session.session_mode() != "ordinary" {
        return Ok(Vec::new());
    }
    let cur_rev = session.active_content_revision();
    let mut lods = Vec::new();
    for lod in session
        .lods
        .iter()
        .filter(|lod| lod.source_revision == cur_rev)
    {
        if lod.mesh.vertices.is_empty() || lod.mesh.faces.is_empty() {
            continue;
        }
        let (tri, normals) = mesh_model::shading::triangulate_with_corner_normals(&lod.mesh)?;
        let triangle_materials = tri
            .triangle_faces
            .iter()
            .map(|fid| lod.mesh.faces.get(fid).map_or(0, |f| f.material))
            .collect::<Vec<_>>();
        lods.push(json!({
            "level": lod.level,
            "target_triangles": lod.target_triangles,
            "actual_triangles": lod.actual_triangles,
            "max_distance_error": lod.max_distance_error,
            "max_normal_error_deg": lod.max_normal_error_deg,
            "positions": tri.mesh.positions,
            "triangles": tri.mesh.triangles,
            "corner_normals": normals,
            "triangle_materials": triangle_materials,
        }));
    }
    Ok(lods)
}

fn build_colliders(session: &crate::Session) -> Vec<Value> {
    if session.session_mode() != "ordinary" {
        return Vec::new();
    }
    let cur_rev = session.active_content_revision();
    let mut colliders = Vec::new();
    for col in session
        .colliders
        .iter()
        .filter(|col| col.source_revision == cur_rev)
    {
        let col_tri_count = mesh_model::triangulate(&col.mesh)
            .map(|t| t.mesh.triangles.len())
            .unwrap_or_else(|_| {
                col.mesh
                    .faces
                    .values()
                    .map(|f| f.vertices.len().saturating_sub(2))
                    .sum()
            });
        let slots = col
            .mesh
            .vertices
            .keys()
            .enumerate()
            .map(|(i, &id)| (id, i))
            .collect::<BTreeMap<_, _>>();
        let positions_vec = col.mesh.vertices.values().copied().collect::<Vec<_>>();
        let edges_vec = if !col.mesh.edges.is_empty() {
            col.mesh
                .edges
                .values()
                .filter_map(|edge| {
                    Some([
                        *slots.get(&edge.vertices[0])?,
                        *slots.get(&edge.vertices[1])?,
                    ])
                })
                .collect::<Vec<_>>()
        } else {
            let mut edge_set = BTreeSet::new();
            for face in col.mesh.faces.values() {
                let n = face.vertices.len();
                if n >= 2 {
                    for i in 0..n {
                        if let (Some(&a), Some(&b)) = (
                            slots.get(&face.vertices[i]),
                            slots.get(&face.vertices[(i + 1) % n]),
                        ) {
                            let pair = if a < b { [a, b] } else { [b, a] };
                            edge_set.insert(pair);
                        }
                    }
                }
            }
            edge_set.into_iter().collect::<Vec<_>>()
        };
        colliders.push(json!({
            "name": col.name,
            "kind": col.kind,
            "vertices": col.mesh.vertices.len(),
            "triangles": col_tri_count,
            "bounds": {
                "min": col.bounds.0,
                "max": col.bounds.1,
            },
            "positions": positions_vec,
            "edges": edges_vec,
        }));
    }
    colliders
}

fn compose_frame_f64(
    parent_rot: [[f64; 3]; 3],
    parent_trans: [f64; 3],
    local: &Frame,
) -> ([[f64; 3]; 3], [f64; 3]) {
    let lr = local.rotation.map(|row| row.map(f64::from));
    let lt = local.translation.map(f64::from);
    let trans = std::array::from_fn(|i| {
        parent_trans[i] + (0..3).map(|j| parent_rot[i][j] * lt[j]).sum::<f64>()
    });
    let rot = std::array::from_fn(|i| {
        std::array::from_fn(|j| (0..3).map(|k| parent_rot[i][k] * lr[k][j]).sum::<f64>())
    });
    (rot, trans)
}

pub(crate) fn compute_bone_heads_tails(
    bones: &[character_skin::Bone],
    children: &[Vec<usize>],
    local_overrides: Option<&[Frame]>,
) -> (Vec<[f32; 3]>, Vec<[f32; 3]>) {
    let mut world_frames: Vec<([[f64; 3]; 3], [f64; 3])> = Vec::with_capacity(bones.len());
    for (i, bone) in bones.iter().enumerate() {
        let local = local_overrides
            .and_then(|frames| frames.get(i))
            .unwrap_or(&bone.rest_local);
        let frame = match bone.parent.and_then(|p| world_frames.get(p as usize)) {
            Some(&(parent_rot, parent_trans)) => compose_frame_f64(parent_rot, parent_trans, local),
            None => (
                local.rotation.map(|row| row.map(f64::from)),
                local.translation.map(f64::from),
            ),
        };
        world_frames.push(frame);
    }

    let heads_f64: Vec<[f64; 3]> = world_frames.iter().map(|&(_, trans)| trans).collect();
    let mut heads = Vec::with_capacity(bones.len());
    let mut tails = Vec::with_capacity(bones.len());

    for (i, bone) in bones.iter().enumerate() {
        let head = heads_f64[i];
        let tail = if !children[i].is_empty() {
            let count = children[i].len() as f64;
            let mut sum = [0.0f64; 3];
            for &child_idx in &children[i] {
                for (dst, &src) in sum.iter_mut().zip(&heads_f64[child_idx]) {
                    *dst += src;
                }
            }
            sum.map(|v| v / count)
        } else if let Some(parent) = bone.parent
            && (parent as usize) < heads_f64.len()
        {
            let parent_head = heads_f64[parent as usize];
            std::array::from_fn(|k| head[k] + 0.35 * (head[k] - parent_head[k]))
        } else {
            head
        };
        heads.push(head.map(|v| v as f32));
        tails.push(tail.map(|v| v as f32));
    }

    (heads, tails)
}

fn pack_vertex_influences(
    influences: Option<&[character_skin::Influence]>,
) -> ([u16; 4], [f32; 4]) {
    let mut joints = [0u16; 4];
    let mut weights = [0.0f32; 4];
    if let Some(infs) = influences {
        let mut sum = 0.0f32;
        for (slot, inf) in infs.iter().take(4).enumerate() {
            joints[slot] = u16::try_from(inf.bone).unwrap_or(0);
            let w = if inf.weight.is_finite() && inf.weight > 0.0 {
                inf.weight
            } else {
                0.0
            };
            weights[slot] = w;
            sum += w;
        }
        if sum > 0.0 {
            for w in &mut weights {
                *w /= sum;
            }
        } else {
            weights[0] = 1.0;
        }
    } else {
        weights[0] = 1.0;
    }
    (joints, weights)
}

pub(crate) fn compute_bone_rest_world_matrices(bones: &[character_skin::Bone]) -> Vec<[f32; 16]> {
    let mut world_frames: Vec<([[f64; 3]; 3], [f64; 3])> = Vec::with_capacity(bones.len());
    let mut mats = Vec::with_capacity(bones.len());
    for bone in bones {
        let frame = match bone.parent.and_then(|p| world_frames.get(p as usize)) {
            Some(&(parent_rot, parent_trans)) => {
                compose_frame_f64(parent_rot, parent_trans, &bone.rest_local)
            }
            None => (
                bone.rest_local.rotation.map(|row| row.map(f64::from)),
                bone.rest_local.translation.map(f64::from),
            ),
        };
        let (r, t) = frame;
        mats.push([
            r[0][0] as f32,
            r[1][0] as f32,
            r[2][0] as f32,
            0.0,
            r[0][1] as f32,
            r[1][1] as f32,
            r[2][1] as f32,
            0.0,
            r[0][2] as f32,
            r[1][2] as f32,
            r[2][2] as f32,
            0.0,
            t[0] as f32,
            t[1] as f32,
            t[2] as f32,
            1.0,
        ]);
        world_frames.push(frame);
    }
    mats
}

pub(crate) fn ragdoll_capsule_to_json(cap: &PackRagdollCapsule) -> Value {
    json!({
        "bone_index": cap.bone_index,
        "bone_name": cap.bone_name,
        "parent_bone": cap.parent_bone,
        "start": cap.start,
        "end": cap.end,
        "radius": cap.radius,
        "mass_kg": cap.mass_kg,
        "has_joint_limit": cap.has_joint_limit,
        "swing_x_rad": cap.swing_x_rad,
        "swing_y_rad": cap.swing_y_rad,
        "twist_min_rad": cap.twist_min_rad,
        "twist_max_rad": cap.twist_max_rad,
        "damping": cap.damping,
    })
}

pub(crate) fn socket_to_json(sock: &PackSocket) -> Value {
    json!({
        "name": sock.name,
        "bone_index": sock.bone_index,
        "bone_name": sock.bone_name,
        "local_translation": sock.local_translation,
        "local_rotation_quat": sock.local_rotation_quat,
    })
}

fn build_skeleton(
    character_skin: Option<&character_skin::Definition>,
    character_ragdoll: Option<&character_skin::RagdollSpec>,
    character_sockets: &[PackSocket],
    mesh: Option<&PolyMesh>,
    tri_vertex_ids: &[VertexId],
) -> Option<Value> {
    let def = character_skin?;
    if def.bones.is_empty() {
        return None;
    }

    let mut children: Vec<Vec<usize>> = vec![Vec::new(); def.bones.len()];
    for (i, bone) in def.bones.iter().enumerate() {
        if let Some(parent) = bone.parent
            && (parent as usize) < def.bones.len()
        {
            children[parent as usize].push(i);
        }
    }

    let (rest_heads, rest_tails) = compute_bone_heads_tails(&def.bones, &children, None);
    let rest_world_mats = compute_bone_rest_world_matrices(&def.bones);
    let bones_json: Vec<Value> = def
        .bones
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

    let (skin_joints, skin_weights, morph_targets_json) = if let Some(mesh) = mesh
        && !tri_vertex_ids.is_empty()
    {
        let vid_to_ordinal: BTreeMap<VertexId, usize> = mesh
            .vertices
            .keys()
            .enumerate()
            .map(|(ord, &vid)| (vid, ord))
            .collect();
        let mut ordinal_to_pos_idx: BTreeMap<usize, usize> = BTreeMap::new();
        let mut joints = Vec::with_capacity(tri_vertex_ids.len());
        let mut weights = Vec::with_capacity(tri_vertex_ids.len());
        for (pos_idx, &vid) in tri_vertex_ids.iter().enumerate() {
            let ordinal = vid_to_ordinal.get(&vid).copied();
            if let Some(ord) = ordinal {
                ordinal_to_pos_idx.insert(ord, pos_idx);
            }
            let infs = ordinal
                .and_then(|ord| def.weights.get(ord))
                .map(Vec::as_slice);
            let (j, w) = pack_vertex_influences(infs);
            joints.push(j);
            weights.push(w);
        }
        let morphs: Vec<Value> = def
            .morph_targets
            .iter()
            .map(|m| {
                let deltas: Vec<Value> = m
                    .deltas
                    .iter()
                    .filter_map(|d| {
                        let &pos_idx = ordinal_to_pos_idx.get(&(d.vertex as usize))?;
                        Some(json!([pos_idx, d.offset[0], d.offset[1], d.offset[2]]))
                    })
                    .collect();
                json!({
                    "name": m.name,
                    "deltas": deltas,
                })
            })
            .collect();
        (joints, weights, morphs)
    } else {
        let mut joints = Vec::with_capacity(def.weights.len());
        let mut weights = Vec::with_capacity(def.weights.len());
        for infs in &def.weights {
            let (j, w) = pack_vertex_influences(Some(infs.as_slice()));
            joints.push(j);
            weights.push(w);
        }
        let morphs: Vec<Value> = def
            .morph_targets
            .iter()
            .map(|m| {
                let deltas: Vec<Value> = m
                    .deltas
                    .iter()
                    .map(|d| json!([d.vertex, d.offset[0], d.offset[1], d.offset[2]]))
                    .collect();
                json!({
                    "name": m.name,
                    "deltas": deltas,
                })
            })
            .collect();
        (joints, weights, morphs)
    };

    let clips: Vec<&str> = def.clips.iter().map(|clip| clip.name.as_str()).collect();
    let clip_tracks: Vec<Value> = def
        .clips
        .iter()
        .map(|clip| {
            let mut sorted_keys: Vec<&character_skin::PoseKey> = clip
                .keys
                .iter()
                .filter(|key| key.time.is_finite())
                .collect();
            sorted_keys.sort_by(|a, b| a.time.total_cmp(&b.time));
            let duration = sorted_keys.last().map_or(0.0_f32, |key| key.time.max(0.0));
            let mut keys_json: Vec<Value> = Vec::with_capacity(sorted_keys.len());
            let mut skin_matrices: Vec<Vec<[f32; 16]>> = Vec::with_capacity(sorted_keys.len());
            let mut morph_weights: Vec<Vec<f32>> = Vec::with_capacity(sorted_keys.len());
            for key in sorted_keys {
                let (heads, tails) = compute_bone_heads_tails(
                    &def.bones,
                    &children,
                    Some(&key.pose.local_transforms),
                );
                keys_json.push(json!({
                    "time": key.time,
                    "heads": heads,
                    "tails": tails,
                }));
                skin_matrices.push(character_skin::skin_matrices_for_pose(def, &key.pose));
                let frame_morphs: Vec<f32> = def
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

    let ragdoll_capsules_json: Vec<Value> = character_ragdoll
        .map(|spec| {
            spec.capsules
                .iter()
                .map(|cap| ragdoll_capsule_to_json(&PackRagdollCapsule::from_bone_capsule(cap)))
                .collect()
        })
        .unwrap_or_default();
    let sockets_json: Vec<Value> = character_sockets.iter().map(socket_to_json).collect();

    Some(json!({
        "bone_count": def.bones.len(),
        "clip_count": def.clips.len(),
        "morph_target_count": def.morph_targets.len(),
        "bones": bones_json,
        "clips": clips,
        "clip_tracks": clip_tracks,
        "skin_joints": skin_joints,
        "skin_weights": skin_weights,
        "morph_targets": morph_targets_json,
        "ragdoll_capsules": ragdoll_capsules_json,
        "sockets": sockets_json,
    }))
}

pub(crate) fn infer_texture_kind(uri: &str) -> &'static str {
    let lower = uri.to_ascii_lowercase();
    if lower.contains("_terrain_splatmap") || lower.contains("splatmap") {
        "splatmap"
    } else if lower.ends_with("_albedo.png") {
        "albedo"
    } else if lower.ends_with("_mr.png") {
        "metallic_roughness"
    } else if lower.ends_with("_normal.png") {
        "normal"
    } else if lower.ends_with("_ao.png") {
        "ao"
    } else if lower.ends_with("_curvature.png") {
        "curvature"
    } else {
        "texture"
    }
}

fn build_embedded_textures(embedded_textures: &BTreeMap<String, Vec<u8>>) -> Vec<Value> {
    embedded_textures
        .iter()
        .map(|(uri, png_bytes)| {
            let encoded = BASE64_STANDARD.encode(png_bytes);
            json!({
                "uri": uri,
                "kind": infer_texture_kind(uri),
                "byte_length": png_bytes.len(),
                "data_url": format!("data:image/png;base64,{encoded}"),
            })
        })
        .collect()
}

pub(crate) fn session_asset_counts(session: &crate::Session) -> SessionAssetCounts {
    let is_ordinary = session.session_mode() == "ordinary";
    let cur_rev = session.active_content_revision();
    let lod_count = if is_ordinary {
        session
            .lods
            .iter()
            .filter(|lod| {
                lod.source_revision == cur_rev
                    && !lod.mesh.vertices.is_empty()
                    && !lod.mesh.faces.is_empty()
            })
            .count()
    } else {
        0
    };
    let collider_count = if is_ordinary {
        session
            .colliders
            .iter()
            .filter(|col| col.source_revision == cur_rev)
            .count()
    } else {
        0
    };
    let material_count = session.materials.len();
    let (skin_bone_count, skin_clip_count) = if is_ordinary {
        session
            .character_skin
            .as_ref()
            .map_or((0, 0), |def| (def.bones.len(), def.clips.len()))
    } else {
        (0, 0)
    };
    let embedded_texture_count = if is_ordinary {
        session.embedded_textures.len()
    } else {
        0
    };
    SessionAssetCounts {
        lod_count,
        collider_count,
        material_count,
        skin_bone_count,
        skin_clip_count,
        embedded_texture_count,
    }
}

pub(crate) fn build_session_snapshot_json(
    session: &crate::Session,
    mesh: &PolyMesh,
    document: &str,
    revision: u64,
    backend: &str,
) -> Result<String> {
    let (mut snapshot, bounds, tri_vertex_ids) =
        build_base_snapshot(mesh, document, revision, backend)?;
    let viewer = build_viewer_materials(session);
    let (face_roles, roles) = build_roles(session, mesh);
    let lods = build_lods(session)?;
    let colliders = build_colliders(session);
    let is_ordinary = session.session_mode() == "ordinary";
    let skeleton = if is_ordinary {
        build_skeleton(
            session.character_skin.as_ref(),
            session.character_ragdoll.as_ref(),
            &session.character_sockets,
            Some(mesh),
            &tri_vertex_ids,
        )
    } else {
        None
    };
    let embedded_textures = if is_ordinary && !session.embedded_textures.is_empty() {
        build_embedded_textures(&session.embedded_textures)
    } else {
        Vec::new()
    };

    if let Some(obj) = snapshot.as_object_mut() {
        obj.insert("bounds".to_owned(), bounds);
        obj.insert("viewer".to_owned(), viewer);
        obj.insert("face_roles".to_owned(), serde_json::to_value(&face_roles)?);
        obj.insert("roles".to_owned(), Value::Array(roles));
        obj.insert("lods".to_owned(), Value::Array(lods));
        obj.insert("colliders".to_owned(), Value::Array(colliders));
        if let Some(skel) = skeleton {
            obj.insert("skeleton".to_owned(), skel);
        }
        if !embedded_textures.is_empty() {
            obj.insert(
                "embedded_textures".to_owned(),
                Value::Array(embedded_textures),
            );
        }
    }
    Ok(serde_json::to_string(&snapshot)?)
}

impl LiveServer {
    pub(crate) fn start(port: u16) -> io::Result<Self> {
        let listener = TcpListener::bind(("127.0.0.1", port))?;
        let addr = listener.local_addr()?;
        listener.set_nonblocking(true)?;

        let init_snapshot = empty_snapshot_json("", 0, "");
        let mut history = VecDeque::with_capacity(MAX_HISTORY_ENTRIES);
        history.push_back(RevisionRecord {
            seq: 0,
            revision: 0,
            vertices: 0,
            faces: 0,
            lod_count: 0,
            collider_count: 0,
            material_count: 0,
            skin_bone_count: 0,
            skin_clip_count: 0,
            embedded_texture_count: 0,
            snapshot_json: init_snapshot,
            texture_hashes: Vec::new(),
        });
        let state = Arc::new((
            Mutex::new(LiveState {
                seq: 0,
                revision: 0,
                document_id: String::new(),
                vertices: 0,
                faces: 0,
                lod_count: 0,
                collider_count: 0,
                material_count: 0,
                skin_bone_count: 0,
                skin_clip_count: 0,
                embedded_texture_count: 0,
                history,
                textures: BTreeMap::new(),
                pack_mode: false,
                pack_manifest_json: DEFAULT_PACK_MANIFEST.to_owned(),
                pack_assets: Vec::new(),
                pack_texture_hashes: BTreeSet::new(),
                max_history_entries: MAX_HISTORY_ENTRIES,
                max_history_bytes: MAX_HISTORY_BYTES,
            }),
            Condvar::new(),
        ));
        let shutdown = Arc::new(AtomicBool::new(false));

        let accept_state = Arc::clone(&state);
        let accept_shutdown = Arc::clone(&shutdown);
        let accept_thread = thread::Builder::new()
            .name("mcp-live-accept".into())
            .spawn(move || accept_loop(listener, accept_state, accept_shutdown))?;

        Ok(Self {
            addr,
            state,
            shutdown,
            accept_thread: Some(accept_thread),
        })
    }

    pub(crate) fn start_pack_viewer(
        bind_addr: &str,
        port: u16,
        title: String,
        manifest_json: String,
        asset_snapshots: Vec<String>,
    ) -> std::result::Result<Self, String> {
        let listener = TcpListener::bind((bind_addr, port))
            .map_err(|e| format!("failed to bind {bind_addr}:{port}: {e}"))?;
        let addr = listener
            .local_addr()
            .map_err(|e| format!("failed to query listener address: {e}"))?;
        listener
            .set_nonblocking(true)
            .map_err(|e| format!("failed to configure nonblocking listener: {e}"))?;

        let mut live_state = LiveState {
            seq: 0,
            revision: 0,
            document_id: title.clone(),
            vertices: 0,
            faces: 0,
            lod_count: 0,
            collider_count: 0,
            material_count: 0,
            skin_bone_count: 0,
            skin_clip_count: 0,
            embedded_texture_count: 0,
            history: VecDeque::with_capacity(1),
            textures: BTreeMap::new(),
            pack_mode: true,
            pack_manifest_json: manifest_json,
            pack_assets: Vec::with_capacity(asset_snapshots.len()),
            pack_texture_hashes: BTreeSet::new(),
            max_history_entries: MAX_HISTORY_ENTRIES,
            max_history_bytes: MAX_HISTORY_BYTES,
        };
        for snap in asset_snapshots {
            let (compact, hashes) = live_state.intern_snapshot_textures(snap);
            for h in hashes {
                live_state.pack_texture_hashes.insert(h);
            }
            live_state.pack_assets.push(compact);
        }
        let init_snapshot = live_state
            .pack_assets
            .first()
            .cloned()
            .unwrap_or_else(|| empty_snapshot_json(&title, 0, "mold-preview"));
        let init_hashes: Vec<String> = live_state.pack_texture_hashes.iter().cloned().collect();
        live_state.history.push_back(RevisionRecord {
            seq: 0,
            revision: 0,
            vertices: 0,
            faces: 0,
            lod_count: 0,
            collider_count: 0,
            material_count: 0,
            skin_bone_count: 0,
            skin_clip_count: 0,
            embedded_texture_count: 0,
            snapshot_json: init_snapshot,
            texture_hashes: init_hashes,
        });
        let state = Arc::new((Mutex::new(live_state), Condvar::new()));
        let shutdown = Arc::new(AtomicBool::new(false));

        let accept_state = Arc::clone(&state);
        let accept_shutdown = Arc::clone(&shutdown);
        let accept_thread = thread::Builder::new()
            .name("mold-pack-accept".into())
            .spawn(move || accept_loop(listener, accept_state, accept_shutdown))
            .map_err(|e| format!("failed to spawn preview accept thread: {e}"))?;

        Ok(Self {
            addr,
            state,
            shutdown,
            accept_thread: Some(accept_thread),
        })
    }

    pub fn url(&self) -> String {
        let ip = self.addr.ip();
        let port = self.addr.port();
        if ip.is_unspecified() {
            format!("http://127.0.0.1:{port}/")
        } else if ip.is_ipv6() {
            format!("http://[{ip}]:{port}/")
        } else {
            format!("http://{ip}:{port}/")
        }
    }

    pub fn port(&self) -> u16 {
        self.addr.port()
    }

    pub(crate) fn set_initial(&self, snapshot_json: String, meta: SnapshotMeta) {
        let (lock, _) = &*self.state;
        let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        guard.seq = 0;
        guard.document_id = meta.document_id;
        guard.revision = meta.revision;
        guard.vertices = meta.vertices;
        guard.faces = meta.faces;
        guard.lod_count = meta.lod_count;
        guard.collider_count = meta.collider_count;
        guard.material_count = meta.material_count;
        guard.skin_bone_count = meta.skin_bone_count;
        guard.skin_clip_count = meta.skin_clip_count;
        guard.embedded_texture_count = meta.embedded_texture_count;
        guard.history.clear();
        guard.textures.clear();
        let (compact_json, texture_hashes) = guard.intern_snapshot_textures(snapshot_json);
        guard.history.push_back(RevisionRecord {
            seq: 0,
            revision: meta.revision,
            vertices: meta.vertices,
            faces: meta.faces,
            lod_count: meta.lod_count,
            collider_count: meta.collider_count,
            material_count: meta.material_count,
            skin_bone_count: meta.skin_bone_count,
            skin_clip_count: meta.skin_clip_count,
            embedded_texture_count: meta.embedded_texture_count,
            snapshot_json: compact_json,
            texture_hashes,
        });
    }

    pub(crate) fn publish(&self, snapshot_json: String, meta: SnapshotMeta) {
        let (lock, cvar) = &*self.state;
        {
            let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
            guard.seq = guard.seq.wrapping_add(1);
            let seq = guard.seq;
            guard.document_id = meta.document_id;
            guard.revision = meta.revision;
            guard.vertices = meta.vertices;
            guard.faces = meta.faces;
            guard.lod_count = meta.lod_count;
            guard.collider_count = meta.collider_count;
            guard.material_count = meta.material_count;
            guard.skin_bone_count = meta.skin_bone_count;
            guard.skin_clip_count = meta.skin_clip_count;
            guard.embedded_texture_count = meta.embedded_texture_count;
            let (compact_json, texture_hashes) = guard.intern_snapshot_textures(snapshot_json);
            guard.history.push_back(RevisionRecord {
                seq,
                revision: meta.revision,
                vertices: meta.vertices,
                faces: meta.faces,
                lod_count: meta.lod_count,
                collider_count: meta.collider_count,
                material_count: meta.material_count,
                skin_bone_count: meta.skin_bone_count,
                skin_clip_count: meta.skin_clip_count,
                embedded_texture_count: meta.embedded_texture_count,
                snapshot_json: compact_json,
                texture_hashes,
            });
            guard.evict_history_over_budget();
        }
        cvar.notify_all();
    }
}

impl Drop for LiveServer {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::Release);
        let (_lock, cvar) = &*self.state;
        cvar.notify_all();
        if let Some(handle) = self.accept_thread.take() {
            let _ = handle.join();
        }
    }
}

fn accept_loop(
    listener: TcpListener,
    state: Arc<(Mutex<LiveState>, Condvar)>,
    shutdown: Arc<AtomicBool>,
) {
    while !shutdown.load(Ordering::Acquire) {
        match listener.accept() {
            Ok((stream, _peer)) => {
                if shutdown.load(Ordering::Acquire) {
                    break;
                }
                let _ = stream.set_nonblocking(false);
                let conn_state = Arc::clone(&state);
                let conn_shutdown = Arc::clone(&shutdown);
                let _ = thread::Builder::new()
                    .name("mcp-live-conn".into())
                    .spawn(move || handle_connection(stream, conn_state, conn_shutdown));
            }
            Err(err) if err.kind() == io::ErrorKind::WouldBlock => {
                thread::sleep(ACCEPT_POLL_INTERVAL);
            }
            Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => {
                if shutdown.load(Ordering::Acquire) {
                    break;
                }
                thread::sleep(ACCEPT_POLL_INTERVAL);
            }
        }
    }
}

fn read_http_request(stream: &mut TcpStream) -> io::Result<Option<String>> {
    let mut buf = Vec::with_capacity(1024);
    let mut chunk = [0u8; 1024];
    loop {
        if buf.len() >= MAX_REQUEST_BYTES {
            break;
        }
        let max_read = (MAX_REQUEST_BYTES - buf.len()).min(chunk.len());
        match stream.read(&mut chunk[..max_read]) {
            Ok(0) => {
                if buf.is_empty() {
                    return Ok(None);
                }
                break;
            }
            Ok(n) => {
                buf.extend_from_slice(&chunk[..n]);
                if buf.windows(4).any(|w| w == b"\r\n\r\n") || buf.windows(2).any(|w| w == b"\n\n")
                {
                    break;
                }
            }
            Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
            Err(err) => return Err(err),
        }
    }
    Ok(Some(String::from_utf8_lossy(&buf).into_owned()))
}

fn render_live_html(snapshot_json: &str, pack_mode: bool) -> String {
    let escaped = snapshot_json.replace('<', "\\u003c");
    let live_flag = if pack_mode { "false" } else { "true" };
    let replacement = format!(
        r#"<script>window.__MESH_LIVE_MODE__ = {live_flag};</script><script type="application/json" id="mesh-data">{escaped}</script>"#
    );
    let html = VIEWER_HTML
        .replacen("</style>", &format!("{PACK_BAR_CSS}</style>"), 1)
        .replacen(
            r#"<span class="badge" id="revision"></span></header>"#,
            &format!(r#"{PACK_BAR_HTML}<span class="badge" id="revision"></span></header>"#),
            1,
        )
        .replacen(MESH_DATA_TAG, &replacement, 1);
    html.replacen(
        "</script></html>",
        &format!("</script>{PACK_BOOT_SCRIPT}</html>"),
        1,
    )
}

fn format_revision_event(state: &LiveState) -> String {
    let payload = json!({
        "seq": state.seq,
        "revision": state.revision,
        "document_id": state.document_id,
        "vertices": state.vertices,
        "faces": state.faces,
        "lod_count": state.lod_count,
        "collider_count": state.collider_count,
        "material_count": state.material_count,
        "skin_bone_count": state.skin_bone_count,
        "skin_clip_count": state.skin_clip_count,
        "embedded_texture_count": state.embedded_texture_count,
    });
    let data = serde_json::to_string(&payload).unwrap_or_else(|_| "{}".to_owned());
    format!("event: revision\ndata: {data}\n\n")
}

fn format_revisions_json(state: &LiveState) -> String {
    let revisions = state
        .history
        .iter()
        .map(|rec| {
            json!({
                "seq": rec.seq,
                "revision": rec.revision,
                "vertices": rec.vertices,
                "faces": rec.faces,
                "lod_count": rec.lod_count,
                "collider_count": rec.collider_count,
                "material_count": rec.material_count,
                "skin_bone_count": rec.skin_bone_count,
                "skin_clip_count": rec.skin_clip_count,
                "embedded_texture_count": rec.embedded_texture_count,
            })
        })
        .collect::<Vec<_>>();
    let payload = json!({
        "current_seq": state.seq,
        "revisions": revisions,
    });
    serde_json::to_string(&payload).unwrap_or_else(|_| "{}".to_owned())
}

fn write_http_response_with_cache(
    stream: &mut TcpStream,
    status: &str,
    content_type: &str,
    cache_control: &str,
    body: &[u8],
) -> io::Result<()> {
    let header = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nCache-Control: {cache_control}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(header.as_bytes())?;
    stream.write_all(body)?;
    stream.flush()
}

fn write_http_response(
    stream: &mut TcpStream,
    status: &str,
    content_type: &str,
    body: &[u8],
) -> io::Result<()> {
    write_http_response_with_cache(stream, status, content_type, "no-store", body)
}

fn serve_sse(
    stream: &mut TcpStream,
    state: &Arc<(Mutex<LiveState>, Condvar)>,
    shutdown: &Arc<AtomicBool>,
) {
    let _ = stream.set_nodelay(true);
    let _ = stream.set_read_timeout(None);
    let _ = stream.set_write_timeout(Some(REQUEST_TIMEOUT));

    let headers = concat!(
        "HTTP/1.1 200 OK\r\n",
        "Content-Type: text/event-stream\r\n",
        "Cache-Control: no-cache\r\n",
        "Connection: keep-alive\r\n",
        "X-Accel-Buffering: no\r\n",
        "\r\n",
    );

    let (lock, cvar) = &**state;
    let (mut last_seq, initial_event) = {
        let guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        (guard.seq, format_revision_event(&guard))
    };

    if stream.write_all(headers.as_bytes()).is_err()
        || stream.write_all(initial_event.as_bytes()).is_err()
        || stream.flush().is_err()
    {
        return;
    }

    while !shutdown.load(Ordering::Acquire) {
        let guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        let (guard, wait_result) = cvar
            .wait_timeout_while(guard, SSE_KEEPALIVE_INTERVAL, |st| {
                st.seq == last_seq && !shutdown.load(Ordering::Acquire)
            })
            .unwrap_or_else(|e| e.into_inner());

        if shutdown.load(Ordering::Acquire) {
            break;
        }

        if guard.seq != last_seq {
            last_seq = guard.seq;
            let event_text = format_revision_event(&guard);
            drop(guard);
            if stream.write_all(event_text.as_bytes()).is_err() || stream.flush().is_err() {
                break;
            }
        } else if wait_result.timed_out() {
            drop(guard);
            if stream.write_all(b": keepalive\n\n").is_err() || stream.flush().is_err() {
                break;
            }
        }
    }
}

fn handle_connection(
    mut stream: TcpStream,
    state: Arc<(Mutex<LiveState>, Condvar)>,
    shutdown: Arc<AtomicBool>,
) {
    let _ = stream.set_read_timeout(Some(REQUEST_TIMEOUT));
    let _ = stream.set_write_timeout(Some(REQUEST_TIMEOUT));

    let request = match read_http_request(&mut stream) {
        Ok(Some(req)) => req,
        _ => return,
    };

    let Some(request_line) = request.lines().next() else {
        return;
    };
    let mut parts = request_line.split_whitespace();
    let Some(method) = parts.next() else {
        let _ = write_http_response(
            &mut stream,
            "400 Bad Request",
            "text/plain; charset=utf-8",
            b"Bad Request",
        );
        return;
    };
    let Some(raw_target) = parts.next() else {
        let _ = write_http_response(
            &mut stream,
            "400 Bad Request",
            "text/plain; charset=utf-8",
            b"Bad Request",
        );
        return;
    };

    if method != "GET" {
        let _ = write_http_response(
            &mut stream,
            "405 Method Not Allowed",
            "text/plain; charset=utf-8",
            b"Method Not Allowed",
        );
        return;
    }

    let path = raw_target.split('?').next().unwrap_or(raw_target);
    let wants_tex_urls = query_wants_tex_urls(raw_target);
    match path {
        "/" | "/index.html" => {
            let (snapshot_json, pack_mode) = {
                let (lock, _) = &*state;
                let guard = lock.lock().unwrap_or_else(|e| e.into_inner());
                (guard.latest_snapshot_json().to_owned(), guard.pack_mode)
            };
            let html = render_live_html(&snapshot_json, pack_mode);
            let _ = write_http_response(
                &mut stream,
                "200 OK",
                "text/html; charset=utf-8",
                html.as_bytes(),
            );
        }
        "/snapshot.json" => {
            let snapshot_json = {
                let (lock, _) = &*state;
                let guard = lock.lock().unwrap_or_else(|e| e.into_inner());
                let compact = guard.latest_snapshot_json();
                if wants_tex_urls {
                    compact.to_owned()
                } else {
                    rehydrate_snapshot_textures(compact, &guard.textures)
                }
            };
            let _ = write_http_response(
                &mut stream,
                "200 OK",
                "application/json; charset=utf-8",
                snapshot_json.as_bytes(),
            );
        }
        "/pack.json" => {
            let manifest_json = {
                let (lock, _) = &*state;
                let guard = lock.lock().unwrap_or_else(|e| e.into_inner());
                guard.pack_manifest_json.clone()
            };
            let _ = write_http_response(
                &mut stream,
                "200 OK",
                "application/json; charset=utf-8",
                manifest_json.as_bytes(),
            );
        }
        "/revisions.json" => {
            let body = {
                let (lock, _) = &*state;
                let guard = lock.lock().unwrap_or_else(|e| e.into_inner());
                format_revisions_json(&guard)
            };
            let _ = write_http_response(
                &mut stream,
                "200 OK",
                "application/json; charset=utf-8",
                body.as_bytes(),
            );
        }
        "/events" => {
            serve_sse(&mut stream, &state, &shutdown);
        }
        _ => {
            if let Some(hash) = path
                .strip_prefix("/tex/")
                .and_then(|rest| rest.strip_suffix(".png"))
                && is_valid_tex_hash(hash)
            {
                let blob = {
                    let (lock, _) = &*state;
                    let guard = lock.lock().unwrap_or_else(|e| e.into_inner());
                    guard.textures.get(hash).cloned()
                };
                if let Some(png_bytes) = blob {
                    let _ = write_http_response_with_cache(
                        &mut stream,
                        "200 OK",
                        "image/png",
                        "public, max-age=31536000, immutable",
                        &png_bytes,
                    );
                    return;
                }
            }
            if let Some(idx_str) = path
                .strip_prefix("/pack/asset/")
                .and_then(|rest| rest.strip_suffix(".json"))
                && !idx_str.is_empty()
                && idx_str.bytes().all(|b| b.is_ascii_digit())
                && let Ok(idx) = idx_str.parse::<usize>()
            {
                let found = {
                    let (lock, _) = &*state;
                    let guard = lock.lock().unwrap_or_else(|e| e.into_inner());
                    guard.pack_assets.get(idx).map(|compact| {
                        if wants_tex_urls {
                            compact.clone()
                        } else {
                            rehydrate_snapshot_textures(compact, &guard.textures)
                        }
                    })
                };
                if let Some(snapshot_json) = found {
                    let _ = write_http_response(
                        &mut stream,
                        "200 OK",
                        "application/json; charset=utf-8",
                        snapshot_json.as_bytes(),
                    );
                    return;
                }
            }
            if let Some(seq_str) = path
                .strip_prefix("/snapshot/")
                .and_then(|rest| rest.strip_suffix(".json"))
                && !seq_str.is_empty()
                && seq_str.bytes().all(|b| b.is_ascii_digit())
                && let Ok(seq) = seq_str.parse::<u64>()
            {
                let found = {
                    let (lock, _) = &*state;
                    let guard = lock.lock().unwrap_or_else(|e| e.into_inner());
                    guard.history.iter().find(|rec| rec.seq == seq).map(|rec| {
                        if wants_tex_urls {
                            rec.snapshot_json.clone()
                        } else {
                            rehydrate_snapshot_textures(&rec.snapshot_json, &guard.textures)
                        }
                    })
                };
                if let Some(snapshot_json) = found {
                    let _ = write_http_response(
                        &mut stream,
                        "200 OK",
                        "application/json; charset=utf-8",
                        snapshot_json.as_bytes(),
                    );
                    return;
                }
            }
            let _ = write_http_response(
                &mut stream,
                "404 Not Found",
                "text/plain; charset=utf-8",
                b"Not Found",
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_skeleton_computes_world_heads_tails_and_clips() {
        let def = character_skin::Definition {
            version: 1,
            binding: character_skin::Binding {
                source_revision: 1,
                vertex_count: 1,
                topology_fingerprint: "topo".to_owned(),
                rest_fingerprint: "rest".to_owned(),
            },
            bones: vec![
                character_skin::Bone {
                    name: "root".to_owned(),
                    parent: None,
                    rest_local: Frame {
                        translation: [0.0, 0.0, 1.0],
                        ..Frame::default()
                    },
                },
                character_skin::Bone {
                    name: "child_l".to_owned(),
                    parent: Some(0),
                    rest_local: Frame {
                        translation: [-1.0, 0.0, 1.0],
                        ..Frame::default()
                    },
                },
                character_skin::Bone {
                    name: "child_r".to_owned(),
                    parent: Some(0),
                    rest_local: Frame {
                        translation: [1.0, 0.0, 1.0],
                        ..Frame::default()
                    },
                },
            ],
            weights: Vec::new(),
            morph_targets: Vec::new(),
            clips: vec![character_skin::Clip {
                name: "sway".to_owned(),
                keys: vec![
                    character_skin::PoseKey {
                        time: 0.0,
                        pose: character_skin::Pose::default(),
                    },
                    character_skin::PoseKey {
                        time: 1.0,
                        pose: character_skin::Pose {
                            local_transforms: vec![Frame {
                                rotation: [[0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]],
                                translation: [0.0, 0.0, 1.0],
                            }],
                            morph_weights: BTreeMap::new(),
                        },
                    },
                ],
                events: Vec::new(),
            }],
        };

        let skel =
            build_skeleton(Some(&def), None, &[], None, &[]).expect("expected skeleton JSON");
        assert_eq!(skel["ragdoll_capsules"], json!([]));
        assert_eq!(skel["sockets"], json!([]));
        assert_eq!(skel["bone_count"], json!(3));
        assert_eq!(skel["clip_count"], json!(1));
        assert_eq!(skel["morph_target_count"], json!(0));
        assert_eq!(skel["clips"], json!(["sway"]));
        let bones = skel["bones"].as_array().expect("bones array");
        assert_eq!(bones.len(), 3);
        assert_eq!(bones[0]["index"], json!(0));
        assert_eq!(bones[0]["name"], json!("root"));
        assert_eq!(bones[0]["parent"], Value::Null);
        let assert_vec3 = |val: &Value, expected: [f64; 3]| {
            let arr = val.as_array().expect("expected 3-element array");
            assert_eq!(arr.len(), 3);
            for (actual, exp) in arr.iter().zip(expected) {
                let v = actual.as_f64().expect("numeric coordinate");
                assert!((v - exp).abs() < 1e-5, "expected {exp}, got {v}");
            }
        };
        assert_vec3(&bones[0]["head"], [0.0, 0.0, 1.0]);
        assert_vec3(&bones[0]["tail"], [0.0, 0.0, 2.0]);
        assert_vec3(&bones[1]["head"], [-1.0, 0.0, 2.0]);
        assert_vec3(&bones[1]["tail"], [-1.35, 0.0, 2.35]);
        assert_vec3(&bones[2]["head"], [1.0, 0.0, 2.0]);
        assert_vec3(&bones[2]["tail"], [1.35, 0.0, 2.35]);

        let clip_tracks = skel["clip_tracks"].as_array().expect("clip_tracks array");
        assert_eq!(clip_tracks.len(), 1);
        assert_eq!(clip_tracks[0]["name"], json!("sway"));
        assert!(
            (clip_tracks[0]["duration"].as_f64().expect("duration") - 1.0).abs() < 1e-5,
            "expected duration 1.0"
        );
        let keys = clip_tracks[0]["keys"].as_array().expect("keys array");
        assert_eq!(keys.len(), 2);
        assert!((keys[0]["time"].as_f64().expect("key 0 time") - 0.0).abs() < 1e-5);
        let k0_heads = keys[0]["heads"].as_array().expect("key 0 heads");
        let k0_tails = keys[0]["tails"].as_array().expect("key 0 tails");
        assert_eq!(k0_heads.len(), 3);
        assert_eq!(k0_tails.len(), 3);
        assert_vec3(&k0_heads[0], [0.0, 0.0, 1.0]);
        assert_vec3(&k0_tails[0], [0.0, 0.0, 2.0]);
        assert_vec3(&k0_heads[1], [-1.0, 0.0, 2.0]);
        assert_vec3(&k0_tails[1], [-1.35, 0.0, 2.35]);
        assert_vec3(&k0_heads[2], [1.0, 0.0, 2.0]);
        assert_vec3(&k0_tails[2], [1.35, 0.0, 2.35]);

        assert!((keys[1]["time"].as_f64().expect("key 1 time") - 1.0).abs() < 1e-5);
        let k1_heads = keys[1]["heads"].as_array().expect("key 1 heads");
        let k1_tails = keys[1]["tails"].as_array().expect("key 1 tails");
        assert_eq!(k1_heads.len(), 3);
        assert_eq!(k1_tails.len(), 3);
        assert_vec3(&k1_heads[0], [0.0, 0.0, 1.0]);
        assert_vec3(&k1_tails[0], [0.0, 0.0, 2.0]);
        assert_vec3(&k1_heads[1], [0.0, -1.0, 2.0]);
        assert_vec3(&k1_tails[1], [0.0, -1.35, 2.35]);
        assert_vec3(&k1_heads[2], [0.0, 1.0, 2.0]);
        assert_vec3(&k1_tails[2], [0.0, 1.35, 2.35]);

        let skin_mats = clip_tracks[0]["skin_matrices"]
            .as_array()
            .expect("skin_matrices array");
        assert_eq!(skin_mats.len(), 2);
        assert_eq!(skin_mats[0].as_array().expect("key 0 mats").len(), 3);
        assert_eq!(skin_mats[1].as_array().expect("key 1 mats").len(), 3);
        let morph_weights = clip_tracks[0]["morph_weights"]
            .as_array()
            .expect("morph_weights array");
        assert_eq!(morph_weights.len(), 2);
        assert!(
            morph_weights[0]
                .as_array()
                .expect("key 0 morphs")
                .is_empty()
        );
    }

    #[test]
    fn build_skeleton_aligns_skin_weights_morphs_and_clip_matrices_with_tri_vertex_ids() {
        let mut mesh = PolyMesh::default();
        mesh.vertices.insert(VertexId(10), [0.0, 0.0, 0.0]);
        mesh.vertices.insert(VertexId(20), [1.0, 0.0, 0.0]);
        mesh.vertices.insert(VertexId(30), [0.0, 1.0, 0.0]);
        // Permuted triangulation vertex_ids order: pos_idx 0 -> VertexId(30) (ord 2),
        // pos_idx 1 -> VertexId(10) (ord 0), pos_idx 2 -> VertexId(20) (ord 1).
        let tri_vertex_ids = [VertexId(30), VertexId(10), VertexId(20)];

        let mut morph_key_weights = BTreeMap::new();
        morph_key_weights.insert("inflate".to_owned(), 0.75);

        let def = character_skin::Definition {
            version: 1,
            binding: character_skin::Binding {
                source_revision: 1,
                vertex_count: 3,
                topology_fingerprint: "topo".to_owned(),
                rest_fingerprint: "rest".to_owned(),
            },
            bones: vec![
                character_skin::Bone {
                    name: "root".to_owned(),
                    parent: None,
                    rest_local: Frame::default(),
                },
                character_skin::Bone {
                    name: "tip".to_owned(),
                    parent: Some(0),
                    rest_local: Frame {
                        translation: [0.0, 0.0, 1.0],
                        ..Frame::default()
                    },
                },
            ],
            weights: vec![
                // ord 0 (VertexId 10)
                vec![character_skin::Influence {
                    bone: 0,
                    weight: 1.0,
                }],
                // ord 1 (VertexId 20)
                vec![
                    character_skin::Influence {
                        bone: 0,
                        weight: 0.25,
                    },
                    character_skin::Influence {
                        bone: 1,
                        weight: 0.75,
                    },
                ],
                // ord 2 (VertexId 30)
                vec![character_skin::Influence {
                    bone: 1,
                    weight: 1.0,
                }],
            ],
            morph_targets: vec![character_skin::MorphTarget {
                name: "inflate".to_owned(),
                deltas: vec![
                    character_skin::MorphDelta {
                        vertex: 0, // VertexId(10) -> pos_idx 1
                        offset: [0.1, 0.2, 0.3],
                    },
                    character_skin::MorphDelta {
                        vertex: 2, // VertexId(30) -> pos_idx 0
                        offset: [0.0, 0.5, 0.0],
                    },
                ],
            }],
            clips: vec![character_skin::Clip {
                name: "pulse".to_owned(),
                keys: vec![
                    character_skin::PoseKey {
                        time: 0.0,
                        pose: character_skin::Pose::default(),
                    },
                    character_skin::PoseKey {
                        time: 1.0,
                        pose: character_skin::Pose {
                            local_transforms: vec![
                                Frame::default(),
                                Frame {
                                    translation: [0.0, 0.0, 1.5],
                                    ..Frame::default()
                                },
                            ],
                            morph_weights: morph_key_weights,
                        },
                    },
                ],
                events: Vec::new(),
            }],
        };

        let skel = build_skeleton(Some(&def), None, &[], Some(&mesh), &tri_vertex_ids)
            .expect("expected skeleton");
        assert_eq!(skel["morph_target_count"], json!(1));
        assert_eq!(
            skel["skin_joints"],
            json!([[1, 0, 0, 0], [0, 0, 0, 0], [0, 1, 0, 0]])
        );
        let sw = skel["skin_weights"].as_array().expect("skin_weights");
        assert_eq!(sw.len(), 3);
        assert!((sw[0][0].as_f64().unwrap() - 1.0).abs() < 1e-6);
        assert!((sw[1][0].as_f64().unwrap() - 1.0).abs() < 1e-6);
        assert!((sw[2][0].as_f64().unwrap() - 0.25).abs() < 1e-6);
        assert!((sw[2][1].as_f64().unwrap() - 0.75).abs() < 1e-6);

        let morphs = skel["morph_targets"].as_array().expect("morph_targets");
        assert_eq!(morphs.len(), 1);
        assert_eq!(morphs[0]["name"], json!("inflate"));
        let deltas = morphs[0]["deltas"].as_array().expect("deltas");
        assert_eq!(deltas.len(), 2);
        assert_eq!(deltas[0][0], json!(1)); // ord 0 -> pos_idx 1
        assert_eq!(deltas[1][0], json!(0)); // ord 2 -> pos_idx 0

        let track = &skel["clip_tracks"][0];
        let mats = track["skin_matrices"].as_array().expect("skin_matrices");
        assert_eq!(mats.len(), 2);
        assert_eq!(mats[0].as_array().unwrap().len(), 2);
        assert_eq!(mats[1][1].as_array().unwrap().len(), 16);
        // Bone 1 translated by +0.5 Z in key 1 -> column-major index 14 == 0.5
        assert!((mats[1][1][14].as_f64().unwrap() - 0.5).abs() < 1e-5);

        let mw = track["morph_weights"].as_array().expect("morph_weights");
        assert_eq!(mw.len(), 2);
        assert!((mw[0][0].as_f64().unwrap() - 0.0).abs() < 1e-6);
        assert!((mw[1][0].as_f64().unwrap() - 0.75).abs() < 1e-6);
    }

    #[test]
    fn build_skeleton_serializes_ragdoll_capsules_sockets_and_rest_world_matrices() {
        let def = character_skin::Definition {
            version: 1,
            binding: character_skin::Binding {
                source_revision: 1,
                vertex_count: 1,
                topology_fingerprint: "topo".to_owned(),
                rest_fingerprint: "rest".to_owned(),
            },
            bones: vec![
                character_skin::Bone {
                    name: "pelvis".to_owned(),
                    parent: None,
                    rest_local: Frame {
                        translation: [0.0, 0.0, 1.0],
                        ..Frame::default()
                    },
                },
                character_skin::Bone {
                    name: "head".to_owned(),
                    parent: Some(0),
                    rest_local: Frame {
                        translation: [0.0, 0.0, 0.6],
                        rotation: [[0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]],
                    },
                },
            ],
            weights: Vec::new(),
            morph_targets: Vec::new(),
            clips: Vec::new(),
        };
        let ragdoll = character_skin::RagdollSpec {
            capsules: vec![
                character_skin::BoneCapsule {
                    bone_index: 0,
                    bone_name: "pelvis".to_owned(),
                    parent_bone: None,
                    start: [0.0, 0.0, 0.9],
                    end: [0.0, 0.0, 1.2],
                    radius: 0.18,
                    mass_kg: 12.5,
                    joint_limit: None,
                },
                character_skin::BoneCapsule {
                    bone_index: 1,
                    bone_name: "head".to_owned(),
                    parent_bone: Some(0),
                    start: [0.0, 0.0, 1.5],
                    end: [0.0, 0.0, 1.75],
                    radius: 0.11,
                    mass_kg: 4.5,
                    joint_limit: Some(character_skin::JointLimit {
                        swing_x_rad: 0.7,
                        swing_y_rad: 0.65,
                        twist_min_rad: -0.95,
                        twist_max_rad: 0.95,
                        damping: 0.35,
                    }),
                },
            ],
            total_mass_kg: 17.0,
        };
        let sockets = vec![PackSocket {
            name: "head_crown".to_owned(),
            bone_index: 1,
            bone_name: "head".to_owned(),
            local_translation: [0.0, 0.0, 0.18],
            local_rotation_quat: [0.0, 0.0, 0.0, 1.0],
        }];

        let skel = build_skeleton(Some(&def), Some(&ragdoll), &sockets, None, &[])
            .expect("expected skeleton");

        let bones = skel["bones"].as_array().expect("bones");
        let head_mat = bones[1]["rest_world_matrix"]
            .as_array()
            .expect("head rest_world_matrix");
        assert_eq!(head_mat.len(), 16);
        assert!((head_mat[14].as_f64().unwrap() - 1.6).abs() < 1e-5);
        assert!((head_mat[1].as_f64().unwrap() - 1.0).abs() < 1e-5);
        assert!((head_mat[4].as_f64().unwrap() + 1.0).abs() < 1e-5);

        let caps = skel["ragdoll_capsules"]
            .as_array()
            .expect("ragdoll_capsules");
        assert_eq!(caps.len(), 2);
        assert_eq!(caps[0]["bone_index"], json!(0));
        assert_eq!(caps[0]["bone_name"], json!("pelvis"));
        assert_eq!(caps[0]["parent_bone"], Value::Null);
        assert_eq!(caps[0]["has_joint_limit"], json!(false));
        assert!((caps[0]["radius"].as_f64().unwrap() - 0.18).abs() < 1e-5);
        assert!((caps[0]["mass_kg"].as_f64().unwrap() - 12.5).abs() < 1e-5);

        assert_eq!(caps[1]["bone_index"], json!(1));
        assert_eq!(caps[1]["bone_name"], json!("head"));
        assert_eq!(caps[1]["parent_bone"], json!(0));
        assert_eq!(caps[1]["has_joint_limit"], json!(true));
        assert!((caps[1]["swing_x_rad"].as_f64().unwrap() - 0.7).abs() < 1e-5);
        assert!((caps[1]["swing_y_rad"].as_f64().unwrap() - 0.65).abs() < 1e-5);
        assert!((caps[1]["twist_min_rad"].as_f64().unwrap() + 0.95).abs() < 1e-5);
        assert!((caps[1]["twist_max_rad"].as_f64().unwrap() - 0.95).abs() < 1e-5);
        assert!((caps[1]["damping"].as_f64().unwrap() - 0.35).abs() < 1e-5);

        let socks = skel["sockets"].as_array().expect("sockets");
        assert_eq!(socks.len(), 1);
        assert_eq!(socks[0]["name"], json!("head_crown"));
        assert_eq!(socks[0]["bone_index"], json!(1));
        assert_eq!(socks[0]["bone_name"], json!("head"));
        assert_eq!(socks[0]["local_translation"].as_array().unwrap().len(), 3);
        assert_eq!(socks[0]["local_rotation_quat"].as_array().unwrap().len(), 4);
        assert!((socks[0]["local_translation"][2].as_f64().unwrap() - 0.18).abs() < 1e-5);
        assert!((socks[0]["local_rotation_quat"][3].as_f64().unwrap() - 1.0).abs() < 1e-5);
    }

    #[test]
    fn build_embedded_textures_infers_kinds_and_encodes_base64() {
        let mut textures = BTreeMap::new();
        textures.insert("hull_albedo.png".to_owned(), vec![137, 80, 78, 71]);
        textures.insert("hull_mr.png".to_owned(), vec![1, 2, 3]);
        textures.insert("hull_normal.png".to_owned(), vec![4, 5]);
        textures.insert("baked_ao.png".to_owned(), vec![6]);
        textures.insert("baked_curvature.png".to_owned(), vec![7, 8]);
        textures.insert("custom.png".to_owned(), vec![9]);

        let list = build_embedded_textures(&textures);
        assert_eq!(list.len(), 6);
        let by_uri: BTreeMap<&str, &Value> = list
            .iter()
            .map(|entry| (entry["uri"].as_str().unwrap(), entry))
            .collect();
        assert_eq!(by_uri["hull_albedo.png"]["kind"], json!("albedo"));
        assert_eq!(by_uri["hull_albedo.png"]["byte_length"], json!(4));
        assert_eq!(
            by_uri["hull_albedo.png"]["data_url"],
            json!("data:image/png;base64,iVBORw==")
        );
        assert_eq!(by_uri["hull_mr.png"]["kind"], json!("metallic_roughness"));
        assert_eq!(by_uri["hull_normal.png"]["kind"], json!("normal"));
        assert_eq!(by_uri["baked_ao.png"]["kind"], json!("ao"));
        assert_eq!(by_uri["baked_curvature.png"]["kind"], json!("curvature"));
        assert_eq!(by_uri["custom.png"]["kind"], json!("texture"));
    }

    #[test]
    fn build_base_snapshot_emits_vertex_colors_aligned_with_triangles() {
        use mesh_model::{FaceId, FaceShading, PolyFace};

        let mut mesh = PolyMesh::default();
        mesh.vertices.insert(VertexId(1), [0.0, 0.0, 0.0]);
        mesh.vertices.insert(VertexId(2), [1.0, 0.0, 0.0]);
        mesh.vertices.insert(VertexId(3), [1.0, 1.0, 0.0]);
        mesh.vertices.insert(VertexId(4), [0.0, 1.0, 0.0]);
        mesh.faces.insert(
            FaceId(10),
            PolyFace {
                quad_diagonal: None,
                shading: FaceShading::Flat,
                vertices: vec![VertexId(1), VertexId(2), VertexId(3), VertexId(4)],
                corner_uvs: vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
                material: 0,
                hole_starts: Vec::new(),
                hole_names: Vec::new(),
            },
        );

        let (without_colors, _, _) =
            build_base_snapshot(&mesh, "doc", 1, "test").expect("snapshot without colors");
        assert_eq!(without_colors["has_vertex_colors"], json!(false));
        assert!(
            without_colors["corner_colors"]
                .as_array()
                .expect("corner_colors array")
                .is_empty()
        );
        assert_eq!(
            without_colors["triangles"]
                .as_array()
                .expect("triangles array")
                .len(),
            2
        );

        let palette = [
            [1.0_f32, 0.0, 0.0, 1.0],
            [0.0_f32, 1.0, 0.0, 1.0],
            [0.0_f32, 0.0, 1.0, 1.0],
            [1.0_f32, 1.0, 0.0, 0.5],
        ];
        mesh.game_attributes
            .colors
            .insert(FaceId(10), palette.to_vec());

        let (with_colors, _, _) =
            build_base_snapshot(&mesh, "doc", 2, "test").expect("snapshot with colors");
        assert_eq!(with_colors["has_vertex_colors"], json!(true));
        let tris = with_colors["triangles"]
            .as_array()
            .expect("triangles array");
        let corner_colors = with_colors["corner_colors"]
            .as_array()
            .expect("corner_colors array");
        assert_eq!(corner_colors.len(), tris.len());
        assert_eq!(tris.len(), 2);

        for (tri, tri_colors) in tris.iter().zip(corner_colors) {
            let tri_arr = tri.as_array().expect("triangle indices");
            let col_arr = tri_colors.as_array().expect("triangle corner colors");
            assert_eq!(col_arr.len(), 3);
            for k in 0..3 {
                let v_idx = tri_arr[k].as_u64().expect("vertex index") as usize;
                let expected = palette[v_idx];
                let actual = col_arr[k].as_array().expect("rgba color");
                assert_eq!(actual.len(), 4);
                for ch in 0..4 {
                    let v = actual[ch].as_f64().expect("channel f64");
                    assert!(
                        (v - f64::from(expected[ch])).abs() < 1e-6,
                        "mismatch at corner {k} ch {ch}: expected {}, got {v}",
                        expected[ch]
                    );
                }
            }
        }
    }

    fn http_get(port: u16, path: &str) -> (String, String) {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect to live server");
        stream
            .set_read_timeout(Some(Duration::from_secs(3)))
            .expect("set read timeout");
        let req =
            format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n");
        stream.write_all(req.as_bytes()).expect("write request");
        let mut raw = Vec::new();
        stream.read_to_end(&mut raw).expect("read response");
        let text = String::from_utf8_lossy(&raw).into_owned();
        let (head, body) = text
            .split_once("\r\n\r\n")
            .expect("HTTP header/body delimiter");
        let status = head.lines().next().unwrap_or("").to_owned();
        (status, body.to_owned())
    }

    #[test]
    fn mcp_mode_serves_pack_mode_false_and_404_for_pack_assets() {
        let server = LiveServer::start(0).expect("start MCP live server");
        let port = server.port();
        assert!(port > 0);
        assert_eq!(server.url(), format!("http://127.0.0.1:{port}/"));

        let (status, body) = http_get(port, "/pack.json");
        assert!(status.contains("200 OK"), "unexpected status: {status}");
        let manifest: Value = serde_json::from_str(&body).expect("parse /pack.json");
        assert_eq!(manifest["pack_mode"], json!(false));
        assert_eq!(manifest["assets"], json!([]));
        assert_eq!(manifest["scenes"], json!([]));

        let (status404, _) = http_get(port, "/pack/asset/0.json");
        assert!(
            status404.contains("404 Not Found"),
            "expected 404, got: {status404}"
        );

        let (html_status, html) = http_get(port, "/");
        assert!(html_status.contains("200 OK"));
        assert!(html.contains("window.__MESH_LIVE_MODE__ = true;"));
        assert!(html.contains(r#"id="pack-bar" hidden"#));
        assert!(html.contains(r#"id="pack-asset-select""#));
    }

    #[test]
    fn pack_viewer_serves_manifest_assets_and_studio_html() {
        let snap0 = empty_snapshot_json("crate", 0, "moldpack");
        let snap1 = empty_snapshot_json("barrel", 1, "moldpack");
        let manifest = serde_json::to_string(&json!({
            "pack_mode": true,
            "title": "demo.moldpack",
            "assets": [
                {
                    "index": 0,
                    "name": "crate",
                    "vertices": 8,
                    "triangles": 12,
                    "lods": 1,
                    "colliders": 0,
                    "textures": 0,
                    "has_skin": false,
                    "has_colors": false
                },
                {
                    "index": 1,
                    "name": "barrel",
                    "vertices": 16,
                    "triangles": 24,
                    "lods": 2,
                    "colliders": 1,
                    "textures": 2,
                    "has_skin": false,
                    "has_colors": true
                }
            ],
            "scenes": []
        }))
        .expect("serialize manifest");

        let server = LiveViewportServer::start_pack_viewer(
            "127.0.0.1",
            0,
            "demo.moldpack".to_owned(),
            manifest,
            vec![snap0.clone(), snap1.clone()],
        )
        .expect("start pack viewer");
        let port = server.port();
        assert!(port > 0);

        let (status, body) = http_get(port, "/pack.json");
        assert!(status.contains("200 OK"));
        let parsed: Value = serde_json::from_str(&body).expect("parse /pack.json");
        assert_eq!(parsed["pack_mode"], json!(true));
        assert_eq!(parsed["title"], json!("demo.moldpack"));
        assert_eq!(parsed["assets"].as_array().unwrap().len(), 2);

        let (s0_status, s0_body) = http_get(port, "/snapshot.json");
        assert!(s0_status.contains("200 OK"));
        assert_eq!(s0_body, snap0);

        let (a0_status, a0_body) = http_get(port, "/pack/asset/0.json");
        assert!(a0_status.contains("200 OK"));
        assert_eq!(a0_body, snap0);

        let (a1_status, a1_body) = http_get(port, "/pack/asset/1.json");
        assert!(a1_status.contains("200 OK"));
        assert_eq!(a1_body, snap1);

        let (a9_status, _) = http_get(port, "/pack/asset/9.json");
        assert!(a9_status.contains("404 Not Found"));

        let (html_status, html) = http_get(port, "/");
        assert!(html_status.contains("200 OK"));
        assert!(html.contains("window.__MESH_LIVE_MODE__ = false;"));
        assert!(html.contains(r#"id="pack-bar""#));
        assert!(html.contains(r#"id="pack-asset-select""#));
        assert!(html.contains("/pack/asset/"));
    }

    fn http_get_raw(port: u16, path: &str) -> (String, Vec<u8>) {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect live server");
        stream
            .set_read_timeout(Some(Duration::from_secs(3)))
            .expect("timeout");
        let req =
            format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n");
        stream.write_all(req.as_bytes()).expect("write request");
        let mut raw = Vec::new();
        stream.read_to_end(&mut raw).expect("read response");
        let split = raw
            .windows(4)
            .position(|w| w == b"\r\n\r\n")
            .expect("HTTP header separator");
        let headers = String::from_utf8_lossy(&raw[..split]).into_owned();
        let body = raw[split + 4..].to_vec();
        (headers, body)
    }

    #[test]
    fn content_addressed_tex_store_deduplicates_across_revisions_and_serves_immutable_png() {
        let server = LiveServer::start(0).expect("start live server");
        let port = server.port();

        // Synthetic 32 KiB PNG payload shared across 12 published revisions.
        let mut png_blob = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
        for i in 0..32_760u32 {
            png_blob.push((i.wrapping_mul(31) & 0xff) as u8);
        }
        let expected_hash = fnv1a64_hex(&png_blob);
        let expected_url = format!("/tex/{expected_hash}.png");
        let mut tex_map = BTreeMap::new();
        tex_map.insert("hero_albedo.png".to_owned(), png_blob.clone());
        let embedded = build_embedded_textures(&tex_map);

        for rev in 1..=12u64 {
            let snap = serde_json::to_string(&json!({
                "document": "tex-dedup-doc",
                "revision": rev.to_string(),
                "backend": "reference",
                "positions": [],
                "triangles": [],
                "embedded_textures": embedded,
            }))
            .unwrap();
            server.publish(
                snap,
                SnapshotMeta {
                    document_id: "tex-dedup-doc".into(),
                    revision: rev,
                    vertices: 0,
                    faces: 0,
                    lod_count: 0,
                    collider_count: 0,
                    material_count: 1,
                    skin_bone_count: 0,
                    skin_clip_count: 0,
                    embedded_texture_count: 1,
                },
            );
        }

        // Verify the server stored the 32 KiB blob ONCE (not 12x base64 = ~524 KiB).
        {
            let (lock, _) = &*server.state;
            let guard = lock.lock().unwrap();
            assert_eq!(guard.textures.len(), 1, "expected 1 deduplicated PNG blob");
            assert_eq!(guard.texture_store_bytes(), png_blob.len());
            assert!(
                guard.history_json_bytes() < 8_192,
                "expected compact stripped history JSON across 12 revisions, got {} bytes",
                guard.history_json_bytes()
            );
            assert!(
                guard.retained_history_bytes() < png_blob.len() + 8_192,
                "retained history RAM should stay near 1x texture size"
            );
        }

        // GET /tex/{hash}.png serves raw PNG bytes with immutable cache header.
        let (tex_headers, tex_body) = http_get_raw(port, &expected_url);
        assert!(tex_headers.contains("200 OK"), "{tex_headers}");
        assert!(
            tex_headers.contains("Content-Type: image/png"),
            "{tex_headers}"
        );
        assert!(
            tex_headers.contains("Cache-Control: public, max-age=31536000, immutable"),
            "{tex_headers}"
        );
        assert_eq!(tex_body, png_blob);

        // Unknown / invalid texture hashes return 404.
        let (bad_headers, _) = http_get_raw(port, "/tex/0000000000000000.png");
        assert!(bad_headers.contains("404 Not Found"), "{bad_headers}");

        // ?tex=url serves compact URL-only embedded_textures (zero base64).
        let (url_status, url_body) = http_get(port, "/snapshot.json?tex=url");
        assert!(url_status.contains("200 OK"));
        let url_val: Value = serde_json::from_str(&url_body).unwrap();
        let entry = &url_val["embedded_textures"][0];
        assert_eq!(entry["url"], json!(expected_url));
        assert_eq!(entry["hash"], json!(expected_hash));
        assert!(entry.get("data_url").is_none());

        // Default GET /snapshot.json rehydrates data_url for backward compatibility.
        let (compat_status, compat_body) = http_get(port, "/snapshot.json");
        assert!(compat_status.contains("200 OK"));
        let compat_val: Value = serde_json::from_str(&compat_body).unwrap();
        let compat_entry = &compat_val["embedded_textures"][0];
        assert_eq!(compat_entry["url"], json!(expected_url));
        assert!(
            compat_entry["data_url"]
                .as_str()
                .unwrap_or("")
                .starts_with(DATA_PNG_PREFIX)
        );
    }

    #[test]
    fn history_byte_budget_evicts_oldest_revisions_and_gcs_unreferenced_textures() {
        let server = LiveServer::start(0).expect("start live server");
        {
            let (lock, _) = &*server.state;
            let mut guard = lock.lock().unwrap();
            guard.max_history_bytes = 20_000;
        }

        // Publish 6 revisions each with a unique 6 KiB PNG texture -> 36 KiB total > 20 KiB budget.
        for rev in 1..=6u64 {
            let mut blob = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
            blob.resize(6_000, rev as u8);
            let mut tex_map = BTreeMap::new();
            tex_map.insert(format!("rev_{rev}_albedo.png"), blob);
            let snap = serde_json::to_string(&json!({
                "document": "budget-doc",
                "revision": rev.to_string(),
                "backend": "reference",
                "positions": [],
                "triangles": [],
                "embedded_textures": build_embedded_textures(&tex_map),
            }))
            .unwrap();
            server.publish(
                snap,
                SnapshotMeta {
                    document_id: "budget-doc".into(),
                    revision: rev,
                    vertices: 0,
                    faces: 0,
                    lod_count: 0,
                    collider_count: 0,
                    material_count: 0,
                    skin_bone_count: 0,
                    skin_clip_count: 0,
                    embedded_texture_count: 1,
                },
            );
        }

        let (lock, _) = &*server.state;
        let guard = lock.lock().unwrap();
        assert!(
            guard.retained_history_bytes() <= 20_000,
            "expected retained bytes <= 20000, got {}",
            guard.retained_history_bytes()
        );
        assert!(
            guard.history.len() <= 3 && !guard.history.is_empty(),
            "expected oldest revisions evicted under byte budget, remaining={}",
            guard.history.len()
        );
        assert_eq!(
            guard.textures.len(),
            guard.history.len(),
            "unreferenced texture blobs from evicted revisions must be GC'd"
        );
        assert_eq!(guard.history.back().unwrap().revision, 6);
    }

    #[test]
    fn skeleton_128_bones_serializes_untruncated_and_viewer_uses_rgba32f_bone_texture() {
        let mut bones = Vec::with_capacity(128);
        for i in 0..128u32 {
            bones.push(character_skin::Bone {
                name: format!("bone_{i:03}"),
                parent: if i == 0 { None } else { Some(i - 1) },
                rest_local: Frame {
                    translation: [0.0, 0.0, 0.05],
                    rotation: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
                },
            });
        }
        let def = character_skin::Definition {
            version: 1,
            binding: character_skin::Binding {
                source_revision: 1,
                vertex_count: 1,
                topology_fingerprint: "fp".into(),
                rest_fingerprint: "rfp".into(),
            },
            bones,
            weights: vec![vec![character_skin::Influence {
                bone: 127,
                weight: 1.0,
            }]],
            morph_targets: Vec::new(),
            clips: Vec::new(),
        };

        let skel = build_skeleton(Some(&def), None, &[], None, &[]).expect("128-bone skeleton");
        assert_eq!(skel["bone_count"], json!(128));
        assert_eq!(skel["bones"].as_array().unwrap().len(), 128);
        assert_eq!(skel["bones"][127]["name"], json!("bone_127"));
        assert_eq!(skel["skin_joints"][0][0], json!(127));

        // Verify viewer.html uses WebGL 2 RGBA32F sampler2D uBoneTex + texelFetch with no 64-bone cap.
        assert!(
            !VIEWER_HTML.contains("uBoneMats[64]"),
            "viewer.html must not contain legacy uBoneMats[64] cap"
        );
        assert!(VIEWER_HTML.contains("uniform sampler2D uBoneTex;"));
        assert!(VIEWER_HTML.contains("texelFetch(uBoneTex"));
        assert!(VIEWER_HTML.contains("gl.RGBA32F"));
        assert!(VIEWER_HTML.contains("const MAX_SKIN_BONES = 1024;"));
        assert!(VIEWER_HTML.contains("['Draw calls'"));
        assert!(VIEWER_HTML.contains("['Est. GPU VRAM'"));
    }
}
