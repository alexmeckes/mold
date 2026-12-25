#![forbid(unsafe_code)]
//! Pure-Rust safe orthographic & perspective PBR software rasterizer with custom camera
//! framing (`camera_eye`, `camera_target`, `focus_role`) and 3D debug overlays
//! (`show_bones`, `show_colliders`, `show_sockets`).
//!
//! Designed to be completely session-agnostic (no `mesh-cli`, `mesh-document`, or `mesh-gpu`
//! dependencies) so both AI-agent previews (`mold mcp`) and Rust game engines (`mold`) can
//! share one deterministic visual inspection engine.

pub mod lookdev;
pub mod overlays;
pub mod quality_audit;
mod rasterizer;
pub mod refine;

use mesh_model::{EdgeId, FaceId, PolyMesh, VertexId};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub use lookdev::{
    ColorRampStop, LookdevAlignmentReport, LookdevFeedback, StylePaletteReport, StyleSwatch,
    extract_style_palette, score_against_reference, score_against_reference_with_k,
};
pub use overlays::{ColliderOverlayMesh, OverlayFlags, RenderOverlayData, SocketOverlay};
pub use quality_audit::{
    GameplayAuditAngle, GameplayAuditOptions, GameplayReadabilityReport, GameplayViewMetrics,
    ReadabilityWarning, VisualDefectItem, VisualDefectReport, VisualDiffReport,
    audit_gameplay_readability, audit_mesh_visual_defects, compare_renders_png,
};
pub use rasterizer::{
    CameraView, DEFAULT_SIZE, MAX_SIZE, MIN_SIZE, RenderOptions, RenderOutput, RenderResult,
    RoleLabel, ShadingMode, VariantTile, mesh_bounds, render_character_turnaround_png,
    render_expression_sheet_png, render_png, render_pose_sheet_png, render_variant_grid_png,
};
pub use refine::{
    RefineAction, RefineConfig, RefineIteration, RefineOutput, RefineReport, run_lookdev_refine,
    run_lookdev_refine_with_renderer,
};

/// Error returned by [`mesh_render`](crate) rendering entrypoints.
#[derive(Debug, thiserror::Error)]
pub enum RenderError {
    #[error("{0}")]
    InvalidArgument(String),
    #[error(transparent)]
    Model(#[from] mesh_model::ModelError),
    #[error("PNG encoding failed: {0}")]
    Png(#[from] png::EncodingError),
}

impl From<String> for RenderError {
    fn from(message: String) -> Self {
        Self::InvalidArgument(message)
    }
}

impl From<&str> for RenderError {
    fn from(message: &str) -> Self {
        Self::InvalidArgument(message.to_owned())
    }
}

pub type Result<T> = std::result::Result<T, RenderError>;

/// Flat material color/PBR override used by [`RenderOptions::materials`].
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RenderMaterial {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base_color: Option<[f32; 3]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metallic: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub roughness: Option<f32>,
}

/// Convert a map of `mesh_model` PBR materials into [`RenderMaterial`] color overrides.
pub fn render_materials_from_pbr(
    materials: &BTreeMap<u32, mesh_model::game::export::Material>,
) -> BTreeMap<u32, RenderMaterial> {
    materials
        .iter()
        .map(|(&slot, mat)| {
            (
                slot,
                RenderMaterial {
                    base_color: Some([mat.base_color[0], mat.base_color[1], mat.base_color[2]]),
                    metallic: Some(mat.metallic),
                    roughness: Some(mat.roughness),
                },
            )
        })
        .collect()
}

/// Optional custom camera framing overrides (`camera_eye`, `camera_target`, `focus_role`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CameraOverride {
    /// Explicit world-space camera eye position `[x, y, z]`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub camera_eye: Option<[f32; 3]>,
    /// Explicit world-space camera look-at target `[x, y, z]`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub camera_target: Option<[f32; 3]>,
    /// Optional semantic `$role` name being focused (displayed on HUD badge and used as
    /// a fallback lookup against [`RenderOptions::role_labels`] if `focus_bounds` and
    /// `focus_positions` are empty).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub focus_role: Option<String>,
    /// Optional pre-resolved world-space bounding box `(min, max)` of the focused `$role` region.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub focus_bounds: Option<([f32; 3], [f32; 3])>,
    /// Optional resolved world-space vertex positions belonging to the focused `$role` region.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub focus_positions: Vec<[f32; 3]>,
}

impl CameraOverride {
    /// Returns `true` if any custom camera position, look-at target, or focus region is active.
    pub fn is_active(&self) -> bool {
        self.camera_eye.is_some()
            || self.camera_target.is_some()
            || self.focus_role.is_some()
            || self.focus_bounds.is_some()
            || !self.focus_positions.is_empty()
    }

    /// Returns `true` when an explicit `camera_eye` or `camera_target` look-at override is set.
    pub fn has_custom_look(&self) -> bool {
        self.camera_eye.is_some() || self.camera_target.is_some()
    }

    /// Returns `true` when a `$role` focus box/positions/name is active.
    pub fn has_focus(&self) -> bool {
        self.focus_role.is_some() || self.focus_bounds.is_some() || !self.focus_positions.is_empty()
    }

    /// Build a `CameraOverride` focused tightly on resolved `$role` entities on `mesh`.
    pub fn from_role_entities(
        role_name: impl Into<String>,
        mesh: &PolyMesh,
        faces: &[FaceId],
        edges: &[EdgeId],
        vertices: &[VertexId],
    ) -> Self {
        let focus_bounds = bounds_of_role_entities(mesh, faces, edges, vertices);
        Self {
            focus_role: Some(role_name.into()),
            focus_bounds,
            ..Self::default()
        }
    }
}

/// Compute the tight world-space bounding box `(min, max)` of resolved `$role` face, edge,
/// and vertex entities on `mesh`.
pub fn bounds_of_role_entities(
    mesh: &PolyMesh,
    faces: &[FaceId],
    edges: &[EdgeId],
    vertices: &[VertexId],
) -> Option<([f32; 3], [f32; 3])> {
    let mut lo = [f32::INFINITY; 3];
    let mut hi = [f32::NEG_INFINITY; 3];
    let mut any = false;

    let mut include = |vid: VertexId| {
        if let Some(&p) = mesh.vertices.get(&vid)
            && p.iter().all(|c| c.is_finite())
        {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
            any = true;
        }
    };

    for &fid in faces {
        if let Some(face) = mesh.faces.get(&fid) {
            for &vid in &face.vertices {
                include(vid);
            }
        }
    }
    for &eid in edges {
        if let Some(edge) = mesh.edges.get(&eid) {
            include(edge.vertices[0]);
            include(edge.vertices[1]);
        }
    }
    for &vid in vertices {
        include(vid);
    }

    any.then_some((lo, hi))
}
