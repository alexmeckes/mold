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
    SphericalCap {
        rim_diameter: Scalar,
        rise: Scalar,
        segments: u32,
        rings: u32,
        capped: bool,
    },
    QuadSphere {
        radii: [Scalar; 3],
        divisions: u32,
    },
    RoundedBox {
        size: [Scalar; 3],
        radius: Scalar,
        segments: u32,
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
            Self::SphericalCap {
                rim_diameter,
                rise,
                segments,
                rings,
                capped,
            } => mesh_model::game::Surface::SphericalCap {
                rim_diameter: rim_diameter.evaluate_f64(p)?,
                rise: rise.evaluate_f64(p)?,
                segments: *segments,
                rings: *rings,
                capped: *capped,
            },
            Self::QuadSphere { radii, divisions } => mesh_model::game::Surface::QuadSphere {
                radii: values(radii, p)?,
                divisions: *divisions,
            },
            Self::RoundedBox {
                size,
                radius,
                segments,
            } => mesh_model::game::Surface::RoundedBox {
                size: values(size, p)?,
                radius: radius.evaluate(p)?,
                segments: *segments,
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
    StraightenPlanarUv {
        channel: u32,
        texture_size: [u32; 2],
        pixels_per_unit: Scalar,
        direction_edge: [[Scalar; 3]; 2],
        anchor: [Scalar; 3],
    },
    UnfoldUvStrip {
        #[serde(
            default = "default_strip_rows",
            skip_serializing_if = "strip_rows_is_one"
        )]
        rows: u32,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        seam_path: Vec<[Scalar; 3]>,
        channel: u32,
        texture_size: [u32; 2],
        pixels_per_unit: Scalar,
        start_edge: [[Scalar; 3]; 2],
        anchor: [Scalar; 3],
        #[serde(default, skip_serializing_if = "Option::is_none")]
        seam_edge: Option<Box<[[Scalar; 3]; 2]>>,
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
            Self::StraightenPlanarUv {
                channel,
                texture_size,
                pixels_per_unit,
                direction_edge,
                anchor,
            } => mesh_model::game::Edit::StraightenPlanarUv {
                channel: *channel,
                texture_size: *texture_size,
                pixels_per_unit: pixels_per_unit.evaluate_f64(p)?,
                direction_edge: [
                    [
                        direction_edge[0][0].evaluate_f64(p)?,
                        direction_edge[0][1].evaluate_f64(p)?,
                        direction_edge[0][2].evaluate_f64(p)?,
                    ],
                    [
                        direction_edge[1][0].evaluate_f64(p)?,
                        direction_edge[1][1].evaluate_f64(p)?,
                        direction_edge[1][2].evaluate_f64(p)?,
                    ],
                ],
                anchor: [
                    anchor[0].evaluate_f64(p)?,
                    anchor[1].evaluate_f64(p)?,
                    anchor[2].evaluate_f64(p)?,
                ],
            },
            Self::UnfoldUvStrip {
                rows,
                seam_path,
                channel,
                texture_size,
                pixels_per_unit,
                start_edge,
                anchor,
                seam_edge,
            } => mesh_model::game::Edit::UnfoldUvStrip {
                rows: *rows,
                seam_path: seam_path
                    .iter()
                    .map(|point| scalar_point_f64(point, p))
                    .collect::<Result<Vec<_>>>()?,
                channel: *channel,
                texture_size: *texture_size,
                pixels_per_unit: pixels_per_unit.evaluate_f64(p)?,
                start_edge: scalar_edge_f64(start_edge, p)?,
                anchor: scalar_point_f64(anchor, p)?,
                seam_edge: seam_edge
                    .as_deref()
                    .map(|edge| scalar_edge_f64(edge, p))
                    .transpose()?,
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

#[cfg(test)]
mod straighten_tests {
    use super::*;

    #[test]
    fn straighten_program_roundtrip_preserves_authored_f64() {
        let density = 128.00000000000003_f64;
        let coordinate = 1.0000000000000002_f64;
        let value = serde_json::json!({
            "kind": "straighten_planar_uv", "channel": 0,
            "texture_size": [1024, 512], "pixels_per_unit": density,
            "direction_edge": [[coordinate, 0.0, 0.0], [2.0, 0.0, 0.0]],
            "anchor": [coordinate, 0.0, 0.0]
        });
        let edit: Edit = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(serde_json::to_value(&edit).unwrap(), value);
        let program: Program = serde_json::from_value(serde_json::json!({
            "version": 1, "parameters": {}, "steps": []
        }))
        .unwrap();
        let mesh_model::game::Edit::StraightenPlanarUv {
            pixels_per_unit,
            direction_edge,
            anchor,
            ..
        } = edit.compile(&program).unwrap()
        else {
            panic!("wrong edit")
        };
        assert_eq!(pixels_per_unit, density);
        assert_eq!(direction_edge[0][0], coordinate);
        assert_eq!(anchor[0], coordinate);
        assert!(
            crate::schema::game_contracts()
                .get("straighten_planar_uv")
                .is_some()
        );
    }
}

fn scalar_point_f64(point: &[Scalar; 3], program: &Program) -> Result<[f64; 3]> {
    Ok([
        point[0].evaluate_f64(program)?,
        point[1].evaluate_f64(program)?,
        point[2].evaluate_f64(program)?,
    ])
}

fn default_strip_rows() -> u32 {
    1
}

fn strip_rows_is_one(rows: &u32) -> bool {
    *rows == 1
}

fn scalar_edge_f64(edge: &[[Scalar; 3]; 2], program: &Program) -> Result<[[f64; 3]; 2]> {
    Ok([
        scalar_point_f64(&edge[0], program)?,
        scalar_point_f64(&edge[1], program)?,
    ])
}

#[cfg(test)]
mod unfold_tests {
    use super::*;

    #[test]
    fn unfold_band_program_preserves_f64_seam_path() {
        let coordinate = 1.0000000000000002_f64;
        let program: Program = serde_json::from_value(serde_json::json!({
            "version": 1, "parameters": {}, "steps": []
        }))
        .unwrap();
        let value = serde_json::json!({
            "kind": "unfold_uv_strip", "channel": 0, "rows": 2,
            "texture_size": [1024,512], "pixels_per_unit": 128.0,
            "start_edge": [[coordinate,0.0,0.0],[2.0,0.0,0.0]], "anchor": [coordinate,0.0,0.0],
            "seam_path": [[coordinate,0.0,0.0],[coordinate,1.0,0.0],[coordinate,2.0,0.0]]
        });
        let edit: Edit = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(serde_json::to_value(&edit).unwrap(), value);
        let mesh_model::game::Edit::UnfoldUvStrip {
            rows, seam_path, ..
        } = edit.compile(&program).unwrap()
        else {
            panic!("wrong edit")
        };
        assert_eq!(rows, 2);
        assert_eq!(seam_path.len(), 3);
        assert!(seam_path.iter().all(|point| point[0] == coordinate));
    }

    #[test]
    fn unfold_program_preserves_f64_and_optional_seam() {
        let coordinate = 1.0000000000000002_f64;
        let density = 128.00000000000003_f64;
        let program: Program = serde_json::from_value(serde_json::json!({
            "version": 1, "parameters": {}, "steps": []
        }))
        .unwrap();
        for seam in [
            None,
            Some(serde_json::json!([[coordinate, 0.0, 0.0], [2.0, 0.0, 0.0]])),
        ] {
            let mut value = serde_json::json!({
                "kind": "unfold_uv_strip", "channel": 1,
                "texture_size": [1024,512], "pixels_per_unit": density,
                "start_edge": [[coordinate,0.0,0.0],[2.0,0.0,0.0]],
                "anchor": [coordinate,0.0,0.0]
            });
            if let Some(seam) = seam {
                value["seam_edge"] = seam;
            }
            let edit: Edit = serde_json::from_value(value.clone()).unwrap();
            assert_eq!(serde_json::to_value(&edit).unwrap(), value);
            let mesh_model::game::Edit::UnfoldUvStrip {
                pixels_per_unit,
                start_edge,
                anchor,
                seam_edge,
                rows,
                seam_path,
                ..
            } = edit.compile(&program).unwrap()
            else {
                panic!("wrong edit")
            };
            assert_eq!(rows, 1);
            assert!(seam_path.is_empty());
            assert_eq!(pixels_per_unit, density);
            assert_eq!(start_edge[0][0], coordinate);
            assert_eq!(anchor[0], coordinate);
            assert_eq!(seam_edge.is_some(), value.get("seam_edge").is_some());
            if let Some(edge) = seam_edge {
                assert_eq!(edge[0][0], coordinate);
            }
        }
        assert!(
            crate::schema::game_contracts()
                .get("unfold_uv_strip")
                .is_some()
        );
    }
}

#[cfg(test)]
mod rounded_box_tests {
    use super::*;

    #[test]
    fn rounded_box_scalar_controls_compile_and_roundtrip() {
        let program: Program = serde_json::from_value(serde_json::json!({
            "version": 1,
            "parameters": {"radius": {"value": 0.25, "min": 0.1, "max": 0.4}},
            "steps": []
        }))
        .unwrap();
        let value = serde_json::json!({
            "kind": "rounded_box", "size": [2.0,3.0,4.0],
            "radius": {"parameter": "radius", "scale": 1.0, "offset": 0.0}, "segments": 3
        });
        let surface: Surface = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(serde_json::to_value(&surface).unwrap(), value);
        assert_eq!(
            surface.compile(&program).unwrap(),
            mesh_model::game::Surface::RoundedBox {
                size: [2., 3., 4.],
                radius: 0.25,
                segments: 3,
            }
        );
    }
}

#[cfg(test)]
mod quad_sphere_tests {
    use super::*;

    #[test]
    fn quad_sphere_scalar_controls_compile_and_roundtrip() {
        let program: Program = serde_json::from_value(serde_json::json!({
            "version": 1,
            "parameters": {"radius": {"value": 1.234567890123, "min": 1.0, "max": 2.0}},
            "steps": []
        }))
        .unwrap();
        let value = serde_json::json!({
            "kind": "quad_sphere", "radii": [
                {"parameter": "radius", "scale": 1.0, "offset": 0.0}, 2.0, 3.0
            ], "divisions": 4
        });
        let surface: Surface = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(serde_json::to_value(&surface).unwrap(), value);
        assert_eq!(
            surface.compile(&program).unwrap(),
            mesh_model::game::Surface::QuadSphere {
                radii: [1.234567890123_f64 as f32, 2., 3.],
                divisions: 4,
            }
        );
    }
}

#[cfg(test)]
mod spherical_cap_tests {
    use super::*;

    #[test]
    fn scalar_controls_compile_and_roundtrip() {
        let program: Program = serde_json::from_value(serde_json::json!({
            "version": 1,
            "parameters": {"rise": {"value": 0.234567890123, "min": 0.1, "max": 0.5}},
            "steps": []
        }))
        .unwrap();
        let value = serde_json::json!({
            "kind": "spherical_cap", "rim_diameter": 2.0,
            "rise": {"parameter": "rise", "scale": 1.0, "offset": 0.0},
            "segments": 16, "rings": 4, "capped": true
        });
        let surface: Surface = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(serde_json::to_value(&surface).unwrap(), value);
        assert_eq!(
            surface.compile(&program).unwrap(),
            mesh_model::game::Surface::SphericalCap {
                rim_diameter: 2.,
                rise: 0.234567890123_f64,
                segments: 16,
                rings: 4,
                capped: true,
            }
        );
    }
}
