//! Parameterized game modeling definitions; all continuous controls accept bounded Scalars.
use crate::{
    Result,
    program::{Program, Scalar, values},
};
use serde::{Deserialize, Serialize};
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Surface {
    BezierSweep {
        control_points: Box<[[Scalar; 3]; 4]>,
        segments: u32,
        sides: u32,
        radius: [Scalar; 2],
        width: [Scalar; 2],
        roll: [Scalar; 2],
        up: [Scalar; 3],
        capped: bool,
    },
    Heightfield {
        size: [Scalar; 2],
        divisions: [u32; 2],
        heights: Vec<Scalar>,
        diagonal: mesh_model::game::HeightfieldDiagonal,
        base: Option<Scalar>,
    },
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
            Self::BezierSweep {
                control_points,
                segments,
                sides,
                radius,
                width,
                roll,
                up,
                capped,
            } => mesh_model::game::Surface::BezierSweep {
                control_points: [
                    values(&control_points[0], p)?,
                    values(&control_points[1], p)?,
                    values(&control_points[2], p)?,
                    values(&control_points[3], p)?,
                ],
                segments: *segments,
                sides: *sides,
                radius: values(radius, p)?,
                width: values(width, p)?,
                roll: values(roll, p)?,
                up: values(up, p)?,
                capped: *capped,
            },
            Self::Heightfield {
                size,
                divisions,
                heights,
                diagonal,
                base,
            } => mesh_model::game::Surface::Heightfield {
                size: values(size, p)?,
                divisions: *divisions,
                heights: heights
                    .iter()
                    .map(|h| h.evaluate(p))
                    .collect::<Result<Vec<_>>>()?,
                diagonal: *diagonal,
                base: base.as_ref().map(|b| b.evaluate(p)).transpose()?,
            },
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
#[serde(deny_unknown_fields)]
pub struct UvPin {
    pub face_index: u32,
    pub corner: u32,
    pub uv: [Scalar; 2],
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Edit {
    ConformalUv {
        channel: u32,
        pins: Vec<UvPin>,
    },
    StitchUv {
        channel: u32,
        face_index: u32,
        corner: u32,
    },
    PackUvDensity {
        channel: u32,
        pixels_per_unit: Scalar,
        texture_size: [u32; 2],
        padding_pixels: u32,
    },
    DuplicateRegion {
        offset: [Scalar; 3],
        cap: mesh_model::game::RegionCap,
    },
    SeparateRegion {
        offset: [Scalar; 3],
        cap: mesh_model::game::RegionCap,
    },
    CutRegion {
        origin: [Scalar; 3],
        normal: [Scalar; 3],
    },
    ConnectCorners {
        first: u32,
        second: u32,
    },
    UnwrapDisk {
        channel: u32,
        padding: Scalar,
    },
    UnwrapCharts {
        padding: Scalar,
        channel: u32,
    },
    TexelDensity {
        channel: u32,
        pixels_per_unit: Scalar,
        texture_size: [u32; 2],
    },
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
            Self::ConformalUv { channel, pins } => mesh_model::game::Edit::ConformalUv {
                channel: *channel,
                pins: pins
                    .iter()
                    .map(|pin| {
                        Ok(mesh_model::game::UvPin {
                            face_index: pin.face_index,
                            corner: pin.corner,
                            uv: values(&pin.uv, p)?,
                        })
                    })
                    .collect::<Result<_>>()?,
            },
            Self::StitchUv {
                channel,
                face_index,
                corner,
            } => mesh_model::game::Edit::StitchUv {
                channel: *channel,
                face_index: *face_index,
                corner: *corner,
            },
            Self::PackUvDensity {
                channel,
                pixels_per_unit,
                texture_size,
                padding_pixels,
            } => mesh_model::game::Edit::PackUvDensity {
                channel: *channel,
                pixels_per_unit: pixels_per_unit.evaluate(p)?,
                texture_size: *texture_size,
                padding_pixels: *padding_pixels,
            },
            Self::DuplicateRegion { offset, cap } => mesh_model::game::Edit::DuplicateRegion {
                offset: values(offset, p)?,
                cap: *cap,
            },
            Self::SeparateRegion { offset, cap } => mesh_model::game::Edit::SeparateRegion {
                offset: values(offset, p)?,
                cap: *cap,
            },
            Self::CutRegion { origin, normal } => mesh_model::game::Edit::CutRegion {
                origin: values(origin, p)?,
                normal: values(normal, p)?,
            },
            Self::ConnectCorners { first, second } => mesh_model::game::Edit::ConnectCorners {
                first: *first,
                second: *second,
            },
            Self::UnwrapDisk { channel, padding } => mesh_model::game::Edit::UnwrapDisk {
                channel: *channel,
                padding: padding.evaluate(p)?,
            },
            Self::UnwrapCharts { padding, channel } => mesh_model::game::Edit::UnwrapCharts {
                padding: padding.evaluate(p)?,
                channel: *channel,
            },
            Self::TexelDensity {
                channel,
                pixels_per_unit,
                texture_size,
            } => mesh_model::game::Edit::TexelDensity {
                channel: *channel,
                pixels_per_unit: pixels_per_unit.evaluate(p)?,
                texture_size: *texture_size,
            },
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

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BoundarySelector {
    pub near: [Scalar; 3],
    pub max_distance: Scalar,
}
impl BoundarySelector {
    pub(crate) fn compile(&self, p: &Program) -> Result<mesh_model::game::BoundarySelector> {
        Ok(mesh_model::game::BoundarySelector {
            near: values(&self.near, p)?,
            max_distance: self.max_distance.evaluate(p)?,
        })
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Connect {
    QuadBridge {
        first: BoundarySelector,
        second: BoundarySelector,
        segments: u32,
        twist: u32,
        material: u32,
    },
    GridFill {
        boundary: BoundarySelector,
        columns: u32,
        rows: u32,
        material: u32,
    },
}
impl Connect {
    pub(crate) fn compile(&self, p: &Program) -> Result<mesh_model::game::GameOperation> {
        Ok(match self {
            Self::QuadBridge {
                first,
                second,
                segments,
                twist,
                material,
            } => mesh_model::game::GameOperation::QuadBridge {
                first: first.compile(p)?,
                second: second.compile(p)?,
                segments: *segments,
                twist: *twist,
                material: *material,
            },
            Self::GridFill {
                boundary,
                columns,
                rows,
                material,
            } => mesh_model::game::GameOperation::GridFill {
                boundary: boundary.compile(p)?,
                columns: *columns,
                rows: *rows,
                material: *material,
            },
        })
    }
}
