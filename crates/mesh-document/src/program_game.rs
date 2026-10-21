//! Parameterized game modeling definitions; all continuous controls accept bounded Scalars.
use crate::{
    Result,
    program::{Program, Scalar, values},
};
use serde::{Deserialize, Serialize};
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Surface {
    Grid {
        size: [Scalar; 2],
        divisions: [u32; 2],
    },
    SegmentedBox {
        size: [Scalar; 3],
        divisions: [u32; 3],
    },
    Disc {
        radius: Scalar,
        segments: u32,
    },
    Ring {
        outer_radius: Scalar,
        inner_radius: Scalar,
        segments: u32,
    },
    Wedge {
        size: [Scalar; 3],
    },
    Icosphere {
        radius: Scalar,
        subdivisions: u32,
    },
    Ribbon {
        points: Vec<[Scalar; 3]>,
        width: Scalar,
        up: [Scalar; 3],
    },
}
impl Surface {
    pub(crate) fn compile(&self, p: &Program) -> Result<mesh_model::game::Surface> {
        Ok(match self {
            Self::Grid { size, divisions } => mesh_model::game::Surface::Grid {
                size: values(size, p)?,
                divisions: *divisions,
            },
            Self::SegmentedBox { size, divisions } => mesh_model::game::Surface::SegmentedBox {
                size: values(size, p)?,
                divisions: *divisions,
            },
            Self::Disc { radius, segments } => mesh_model::game::Surface::Disc {
                radius: radius.evaluate(p)?,
                segments: *segments,
            },
            Self::Ring {
                outer_radius,
                inner_radius,
                segments,
            } => mesh_model::game::Surface::Ring {
                outer_radius: outer_radius.evaluate(p)?,
                inner_radius: inner_radius.evaluate(p)?,
                segments: *segments,
            },
            Self::Wedge { size } => mesh_model::game::Surface::Wedge {
                size: values(size, p)?,
            },
            Self::Icosphere {
                radius,
                subdivisions,
            } => mesh_model::game::Surface::Icosphere {
                radius: radius.evaluate(p)?,
                subdivisions: *subdivisions,
            },
            Self::Ribbon { points, width, up } => mesh_model::game::Surface::Ribbon {
                points: points
                    .iter()
                    .map(|v| values(v, p))
                    .collect::<Result<Vec<_>>>()?,
                width: width.evaluate(p)?,
                up: values(up, p)?,
            },
        })
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Projection {
    Planar {
        origin: [Scalar; 3],
        u: [Scalar; 3],
        v: [Scalar; 3],
    },
    Box {
        scale: Scalar,
    },
    Cylindrical {
        origin: [Scalar; 3],
        radius: Scalar,
        height: Scalar,
    },
}
impl Projection {
    pub(crate) fn compile(&self, p: &Program) -> Result<mesh_model::game::Projection> {
        Ok(match self {
            Self::Planar { origin, u, v } => mesh_model::game::Projection::Planar {
                origin: values(origin, p)?,
                u: values(u, p)?,
                v: values(v, p)?,
            },
            Self::Box { scale } => mesh_model::game::Projection::Box {
                scale: scale.evaluate(p)?,
            },
            Self::Cylindrical {
                origin,
                radius,
                height,
            } => mesh_model::game::Projection::Cylindrical {
                origin: values(origin, p)?,
                radius: radius.evaluate(p)?,
                height: height.evaluate(p)?,
            },
        })
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Edit {
    Weld {
        tolerance: Scalar,
    },
    MirrorWeld {
        origin: [Scalar; 3],
        normal: [Scalar; 3],
        tolerance: Scalar,
    },
    FillBoundaries {
        material: u32,
    },
    Solidify {
        thickness: Scalar,
        material: u32,
    },
    TransformFalloff {
        center: [Scalar; 3],
        radius: Scalar,
        matrix: Box<[[Scalar; 3]; 3]>,
        offset: [Scalar; 3],
    },
    Flatten {
        origin: [Scalar; 3],
        normal: [Scalar; 3],
        strength: Scalar,
    },
    Relax {
        iterations: u32,
        strength: Scalar,
        pin_boundary: bool,
    },
    Displace {
        amplitude: Scalar,
        frequency: Scalar,
        seed: u32,
        direction: [Scalar; 3],
    },
    ProjectUv {
        projection: Projection,
        channel: u32,
    },
    UnwrapPack {
        padding: Scalar,
        channel: u32,
    },
    PackUv {
        padding: Scalar,
        channel: u32,
    },
    TrimUv {
        rect: [Scalar; 4],
        channel: u32,
    },
    SetColors {
        rgba: [Scalar; 4],
    },
}
impl Edit {
    pub(crate) fn compile(&self, p: &Program) -> Result<mesh_model::game::Edit> {
        Ok(match self {
            Self::Weld { tolerance } => mesh_model::game::Edit::Weld {
                tolerance: tolerance.evaluate(p)?,
            },
            Self::MirrorWeld {
                origin,
                normal,
                tolerance,
            } => mesh_model::game::Edit::MirrorWeld {
                origin: values(origin, p)?,
                normal: values(normal, p)?,
                tolerance: tolerance.evaluate(p)?,
            },
            Self::FillBoundaries { material } => mesh_model::game::Edit::FillBoundaries {
                material: *material,
            },
            Self::Solidify {
                thickness,
                material,
            } => mesh_model::game::Edit::Solidify {
                thickness: thickness.evaluate(p)?,
                material: *material,
            },
            Self::TransformFalloff {
                center,
                radius,
                matrix,
                offset,
            } => mesh_model::game::Edit::TransformFalloff {
                center: values(center, p)?,
                radius: radius.evaluate(p)?,
                matrix: [
                    values(&matrix[0], p)?,
                    values(&matrix[1], p)?,
                    values(&matrix[2], p)?,
                ],
                offset: values(offset, p)?,
            },
            Self::Flatten {
                origin,
                normal,
                strength,
            } => mesh_model::game::Edit::Flatten {
                origin: values(origin, p)?,
                normal: values(normal, p)?,
                strength: strength.evaluate(p)?,
            },
            Self::Relax {
                iterations,
                strength,
                pin_boundary,
            } => mesh_model::game::Edit::Relax {
                iterations: *iterations,
                strength: strength.evaluate(p)?,
                pin_boundary: *pin_boundary,
            },
            Self::Displace {
                amplitude,
                frequency,
                seed,
                direction,
            } => mesh_model::game::Edit::Displace {
                amplitude: amplitude.evaluate(p)?,
                frequency: frequency.evaluate(p)?,
                seed: *seed,
                direction: values(direction, p)?,
            },
            Self::ProjectUv {
                projection,
                channel,
            } => mesh_model::game::Edit::ProjectUv {
                projection: projection.compile(p)?,
                channel: *channel,
            },
            Self::UnwrapPack { padding, channel } => mesh_model::game::Edit::UnwrapPack {
                padding: padding.evaluate(p)?,
                channel: *channel,
            },
            Self::PackUv { padding, channel } => mesh_model::game::Edit::PackUv {
                padding: padding.evaluate(p)?,
                channel: *channel,
            },
            Self::TrimUv { rect, channel } => mesh_model::game::Edit::TrimUv {
                rect: values(rect, p)?,
                channel: *channel,
            },
            Self::SetColors { rgba } => mesh_model::game::Edit::SetColors {
                rgba: values(rgba, p)?,
            },
        })
    }
}
