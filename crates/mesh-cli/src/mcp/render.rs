//! Thin MCP adapter delegating preview rendering to the standalone `mesh-render` crate.
use crate::{Result, Session, protocol::ViewMaterial};
use mesh_document::{EntityRef, Selection};
use mesh_model::{EdgeId, FaceId, PolyMesh, VertexId};
use std::collections::BTreeMap;

pub(crate) use mesh_render::{
    CameraOverride, CameraView, DEFAULT_SIZE, MAX_SIZE, MIN_SIZE, OverlayFlags, RenderMaterial,
    RenderOptions, RenderOutput, RenderOverlayData, RenderResult, RoleLabel, ShadingMode,
    VariantTile, mesh_bounds,
};

pub(crate) fn view_materials_from_session(session: &Session) -> BTreeMap<u32, ViewMaterial> {
    session
        .document
        .game_assets()
        .materials
        .iter()
        .map(|(&slot, mat)| {
            (
                slot,
                ViewMaterial {
                    base_color: Some(vec![
                        f64::from(mat.base_color[0]),
                        f64::from(mat.base_color[1]),
                        f64::from(mat.base_color[2]),
                    ]),
                    metallic: Some(f64::from(mat.metallic)),
                    roughness: Some(f64::from(mat.roughness)),
                    base_color_texture: None,
                },
            )
        })
        .collect()
}

pub(crate) fn render_materials_from_view(
    overrides: &BTreeMap<u32, ViewMaterial>,
) -> BTreeMap<u32, RenderMaterial> {
    overrides
        .iter()
        .map(|(&slot, mat)| {
            let base_color = mat
                .base_color
                .as_ref()
                .and_then(|c| (c.len() >= 3).then(|| [c[0] as f32, c[1] as f32, c[2] as f32]));
            (
                slot,
                RenderMaterial {
                    base_color,
                    metallic: mat.metallic.map(|v| v as f32),
                    roughness: mat.roughness.map(|v| v as f32),
                },
            )
        })
        .collect()
}

fn lookup_selection<'a>(
    outputs: &'a BTreeMap<String, Selection>,
    selections: &'a BTreeMap<String, Selection>,
    raw_name: &str,
) -> Option<&'a Selection> {
    let trimmed = raw_name.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(sel) = outputs.get(trimmed).or_else(|| selections.get(trimmed)) {
        return Some(sel);
    }
    let stripped = trimmed.trim_start_matches('$');
    if let Some(sel) = outputs.get(stripped).or_else(|| selections.get(stripped)) {
        return Some(sel);
    }
    let prefixed = format!("${stripped}");
    outputs.get(&prefixed).or_else(|| selections.get(&prefixed))
}

fn camera_override_from_selection(
    role_name: &str,
    mesh: &PolyMesh,
    selection: &Selection,
) -> Result<CameraOverride> {
    let mut faces: Vec<FaceId> = Vec::new();
    let mut edges: Vec<EdgeId> = Vec::new();
    let mut vertices: Vec<VertexId> = Vec::new();
    for entity in &selection.entities {
        match *entity {
            EntityRef::Face(fid) => faces.push(fid),
            EntityRef::Edge(eid) => edges.push(eid),
            EntityRef::Vertex(vid) => vertices.push(vid),
        }
    }
    let camera = CameraOverride::from_role_entities(role_name, mesh, &faces, &edges, &vertices);
    if camera.focus_bounds.is_none() {
        return Err(format!(
            "render_preview focus_role {role_name:?} resolved to an empty entity set on the active mesh"
        )
        .into());
    }
    Ok(camera)
}

pub(crate) fn resolve_focus_role(
    session: &Session,
    token: Option<&str>,
    mesh: &PolyMesh,
    role_name: &str,
) -> Result<CameraOverride> {
    let (outputs, selections) = match session.session_mode() {
        "ordinary" => {
            let content = if let Some(tok) = token {
                let pending = session.pending.get(tok).ok_or("unknown preview token")?;
                session.guard(pending.base_revision())?;
                pending.preview()
            } else {
                session.document.content()
            };
            (&content.outputs, &content.selections)
        }
        "precise" => {
            let content = if let Some(tok) = token {
                let pending = session
                    .precise_pending
                    .get(tok)
                    .ok_or("unknown precise preview token")?;
                let doc = session.precise.as_ref().ok_or("no precise document")?;
                if pending.base_revision() != doc.revision() {
                    return Err(mesh_document::DocumentError::Stale.into());
                }
                pending.preview()
            } else {
                session
                    .precise
                    .as_ref()
                    .ok_or("no precise document")?
                    .content()
            };
            (&content.outputs, &content.selections)
        }
        _ => {
            return Err(
                "render_preview 'focus_role' is only supported in ordinary or precise sessions"
                    .into(),
            );
        }
    };

    if let Some(sel) = lookup_selection(outputs, selections, role_name) {
        return camera_override_from_selection(role_name, mesh, sel);
    }

    let mut available: Vec<&str> = outputs
        .keys()
        .chain(selections.keys())
        .map(String::as_str)
        .collect();
    available.sort_unstable();
    available.dedup();
    available.truncate(12);
    Err(format!(
        "unknown render_preview focus_role {role_name:?}; available roles: {}",
        if available.is_empty() {
            "(none)".to_owned()
        } else {
            available.join(", ")
        }
    )
    .into())
}

pub(crate) fn render_png(mesh: &PolyMesh, opts: &RenderOptions<'_>) -> Result<RenderOutput> {
    mesh_render::render_png(mesh, opts).map_err(|e| e.to_string().into())
}

pub(crate) fn render_character_turnaround_png(
    mesh: &PolyMesh,
    opts: &RenderOptions<'_>,
) -> Result<RenderOutput> {
    mesh_render::render_character_turnaround_png(mesh, opts).map_err(|e| e.to_string().into())
}

pub(crate) fn render_expression_sheet_png(
    mesh: &PolyMesh,
    skin: &mesh_model::character_skin::Definition,
    morph_names: Option<&[String]>,
    opts: &RenderOptions<'_>,
) -> Result<RenderOutput> {
    mesh_render::render_expression_sheet_png(mesh, skin, morph_names, opts)
        .map_err(|e| e.to_string().into())
}

pub(crate) fn render_pose_sheet_png(
    mesh: &PolyMesh,
    skin: &mesh_model::character_skin::Definition,
    clip_name: Option<&str>,
    opts: &RenderOptions<'_>,
) -> Result<RenderOutput> {
    mesh_render::render_pose_sheet_png(mesh, skin, clip_name, opts)
        .map_err(|e| e.to_string().into())
}

pub(crate) fn render_variant_grid_png(
    tiles: &[VariantTile<'_>],
    tile_size: u32,
) -> Result<RenderResult> {
    mesh_render::render_variant_grid_png(tiles, tile_size).map_err(|e| e.to_string().into())
}
