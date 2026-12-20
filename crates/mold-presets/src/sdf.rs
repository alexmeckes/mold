//! Signed Distance Field (SDF) primitive and smooth-boolean node descriptions used by
//! parametric character preset builders and the `mesh-model` SDF sculptor.

use serde::{Deserialize, Serialize};

fn default_torus_axis() -> [f64; 3] {
    [0.0, 0.0, 1.0]
}

/// Implicit primitive shape for [`SdfNode`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schemars", derive(schemars::JsonSchema))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SdfPrimitiveKind {
    Sphere {
        center: [f64; 3],
        radius: f64,
    },
    /// Tapered capsule (exact round-cone SDF) — ideal for limbs, torso, neck, fingers, and tails.
    Capsule {
        start: [f64; 3],
        end: [f64; 3],
        radius_start: f64,
        radius_end: f64,
    },
    /// Oriented ellipsoid with XYZ Euler rotation in degrees (`Rz * Ry * Rx`).
    Ellipsoid {
        center: [f64; 3],
        radii: [f64; 3],
        #[serde(default)]
        rotation_deg: [f64; 3],
    },
    /// Oriented rounded box with XYZ Euler rotation in degrees (`Rz * Ry * Rx`).
    RoundedBox {
        center: [f64; 3],
        half_extents: [f64; 3],
        #[serde(default)]
        radius: f64,
        #[serde(default)]
        rotation_deg: [f64; 3],
    },
    Torus {
        center: [f64; 3],
        major_radius: f64,
        minor_radius: f64,
        #[serde(default = "default_torus_axis")]
        axis: [f64; 3],
    },
}

/// Smooth CSG boolean operation combining an [`SdfNode`] with the accumulated field.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "schemars", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum SdfBoolOp {
    #[default]
    SmoothUnion,
    SmoothSubtract,
    SmoothIntersect,
}

/// Single implicit primitive node in an SDF smooth-blend sculpt tree.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schemars", derive(schemars::JsonSchema))]
pub struct SdfNode {
    pub kind: SdfPrimitiveKind,
    #[serde(default)]
    pub op: SdfBoolOp,
    #[serde(default)]
    pub blend_radius: f64,
    #[serde(default)]
    pub mirror_x: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}
