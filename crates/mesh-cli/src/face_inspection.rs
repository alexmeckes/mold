//! Complete, bounded observations of one published or privately prepared polygon.
use crate::Result;
use mesh_document::{Content, DocumentError, EntityKind, EntityRef, program::Target};
use mesh_model::{FaceId, FaceShading, VertexId};
use serde::Serialize;

pub(crate) const MAX_CORNERS: usize = 256;
pub(crate) fn corner_limit() -> usize {
    MAX_CORNERS
}

#[derive(Debug, Clone, Copy, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Scope {
    Published,
    UnpublishedCandidate,
}

#[derive(Debug, Serialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Response {
    pub document_id: String,
    /// Published revision; for a private candidate this is its guarded base revision.
    pub revision: u64,
    pub entity_scope: Scope,
    /// Null for published content; otherwise the exact session-scoped preview token.
    pub token: Option<String>,
    pub face: Face,
}
#[derive(Debug, Serialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Face {
    pub id: FaceId,
    pub material: u32,
    pub shading: FaceShading,
    pub corner_count: usize,
    pub uv1_present: bool,
    pub rgba_present: bool,
    pub rings: Vec<Ring>,
}
#[derive(Debug, Serialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Ring {
    /// Null for the first, outer ring; later rings retain their authored hole names.
    pub hole_name: Option<String>,
    /// Stored order, winding and cyclic start are retained without reorientation.
    pub corners: Vec<Corner>,
}
#[derive(Debug, Serialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Corner {
    pub vertex_id: VertexId,
    pub position: [f32; 3],
    pub uv0: [f32; 2],
    pub uv1: Option<[f32; 2]>,
    pub rgba: Option<[f32; 4]>,
}

pub(crate) fn inspect(
    content: &Content,
    target: &Target,
    max_corners: usize,
    document_id: &str,
    revision: u64,
    token: Option<&str>,
) -> Result<Response> {
    if !(1..=MAX_CORNERS).contains(&max_corners) {
        return Err(
            DocumentError::Invalid("inspect_face max_corners must be in 1..=256".into()).into(),
        );
    }
    if target.entity_kind != EntityKind::Face || target.min_count != 1 || target.max_count != 1 {
        return Err(DocumentError::Invalid(
            "inspect_face requires a face target with min_count=max_count=1".into(),
        )
        .into());
    }
    // Resolve only against the requested source. Candidate-only output roles are valid.
    let selection = mesh_document::targets::resolve(content, target)?;
    let id = match selection.entities.as_slice() {
        [EntityRef::Face(id)] => *id,
        _ => {
            return Err(DocumentError::Invalid(
                "inspect_face target must resolve exactly one face".into(),
            )
            .into());
        }
    };
    let face = content.mesh.faces.get(&id).ok_or_else(|| {
        DocumentError::Invalid("inspect_face target references a missing face".into())
    })?;
    if face.vertices.len() > max_corners {
        return Err(DocumentError::Invalid(format!("inspect_face whole face has {} corners, exceeding max_corners {max_corners}; no corners were truncated",face.vertices.len())).into());
    }
    let uv1 = content.mesh.game_attributes.uv1.get(&id);
    let rgba = content.mesh.game_attributes.colors.get(&id);
    if face.corner_uvs.len() != face.vertices.len()
        || uv1.is_some_and(|values| values.len() != face.vertices.len())
        || rgba.is_some_and(|values| values.len() != face.vertices.len())
    {
        return Err(DocumentError::Invalid(
            "inspect_face requires complete stored corner channels".into(),
        )
        .into());
    }
    let mut rings = Vec::new();
    for (index, range) in face.ring_ranges()?.into_iter().enumerate() {
        let mut corners = Vec::with_capacity(range.len());
        for corner in range {
            let vertex_id = face.vertices[corner];
            let position = *content.mesh.vertices.get(&vertex_id).ok_or_else(|| {
                DocumentError::Invalid("inspect_face boundary references a missing vertex".into())
            })?;
            let uv0 = face.corner_uvs[corner];
            let uv1 = uv1.map(|values| values[corner]);
            let rgba = rgba.map(|values| values[corner]);
            if position.iter().chain(&uv0).any(|value| !value.is_finite())
                || uv1.is_some_and(|values| values.iter().any(|value| !value.is_finite()))
                || rgba.is_some_and(|values| {
                    values
                        .iter()
                        .any(|value| !value.is_finite() || !(0.0..=1.0).contains(value))
                })
            {
                return Err(DocumentError::Invalid(
                    "inspect_face requires finite stored positions/UVs and RGBA in 0..1".into(),
                )
                .into());
            }
            corners.push(Corner {
                vertex_id,
                position,
                uv0,
                uv1,
                rgba,
            });
        }
        rings.push(Ring {
            hole_name: if index == 0 {
                None
            } else {
                Some(face.hole_names[index - 1].clone())
            },
            corners,
        });
    }
    Ok(Response {
        document_id: document_id.into(),
        revision,
        entity_scope: if token.is_some() {
            Scope::UnpublishedCandidate
        } else {
            Scope::Published
        },
        token: token.map(str::to_owned),
        face: Face {
            id,
            material: face.material,
            shading: face.shading,
            corner_count: face.vertices.len(),
            uv1_present: uv1.is_some(),
            rgba_present: rgba.is_some(),
            rings,
        },
    })
}
