//! Bounded ordinary cross-sections from one guarded published/private content.
use crate::{Result, face_inspection::Scope};
use mesh_document::{Content, DocumentError, EntityKind, EntityRef, program::Target};
use mesh_model::{plane_trim::Plane, precise::cutting::SectionReport};
use serde::Serialize;

#[derive(Debug, Serialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Response {
    pub document_id: String,
    /// Published revision, or guarded base revision for a private candidate.
    pub revision: u64,
    pub entity_scope: Scope,
    /// Null for published content; exact live session token for a candidate.
    pub token: Option<String>,
    pub read_only: bool,
    pub document_changed: bool,
    pub report: SectionReport,
}

pub(crate) fn inspect(
    content: &Content,
    target: &Target,
    plane: &Plane,
    document_id: &str,
    revision: u64,
    token: Option<&str>,
) -> Result<Response> {
    if target.entity_kind != EntityKind::Face
        || target.min_count < 1
        || target.max_count > 2048
        || target.min_count > target.max_count
    {
        return Err(DocumentError::Invalid(
            "inspect_section requires a count-checked face target with 1 <= min_count <= max_count <= 2048".into(),
        ).into());
    }
    // Resolve only against the chosen content, including candidate-only outputs.
    let selection = mesh_document::targets::resolve(content, target)?;
    let faces = selection
        .entities
        .iter()
        .map(|entity| match entity {
            EntityRef::Face(id) => Ok(*id),
            _ => Err(DocumentError::Invalid(
                "inspect_section target must resolve only faces".into(),
            )),
        })
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let report = mesh_model::plane_trim::inspect_section(&content.mesh, &faces, plane)?;
    Ok(Response {
        document_id: document_id.into(),
        revision,
        entity_scope: if token.is_some() {
            Scope::UnpublishedCandidate
        } else {
            Scope::Published
        },
        token: token.map(str::to_owned),
        read_only: true,
        document_changed: false,
        report,
    })
}
