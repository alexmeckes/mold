//! Scalar character controls and semantic vertex mask groups.
use crate::{
    Content, DocumentError, EntityRef, Result,
    program::{Program, Scalar, Target, values},
};
use mesh_model::{EdgeId, VertexId, character_shape as shape};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SelectionMask {
    pub selection: String,
    pub weight: f32,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProgramMask {
    pub target: Target,
    pub weight: Scalar,
}

pub(crate) fn resolve_vertices(c: &Content, name: Option<&str>) -> Result<Vec<VertexId>> {
    let Some(name) = name else {
        return Ok(vec![]);
    };
    let selected = crate::resolve(c, name)?;
    if selected.entities.is_empty() || selected.entities.len() > 4096 {
        return Err(DocumentError::Invalid(
            "character secondary selection requires 1..4096 vertices".into(),
        ));
    }
    selected
        .entities
        .into_iter()
        .map(|e| match e {
            EntityRef::Vertex(v) => Ok(v),
            _ => Err(DocumentError::Invalid(
                "character secondary selection requires vertices".into(),
            )),
        })
        .collect()
}
pub(crate) fn resolve_masks(
    c: &Content,
    groups: &[SelectionMask],
) -> Result<Vec<shape::VertexMaskGroup>> {
    if groups.len() > 256 {
        return Err(DocumentError::Invalid(
            "character masks exceed 256 groups".into(),
        ));
    }
    let mut seen = BTreeSet::new();
    groups
        .iter()
        .map(|g| {
            if !g.weight.is_finite() || !(0.0..=1.0).contains(&g.weight) {
                return Err(DocumentError::Invalid(
                    "character mask weight requires [0,1]".into(),
                ));
            }
            let vertices = resolve_vertices(c, Some(&g.selection))?;
            if vertices.iter().any(|v| !seen.insert(*v)) || seen.len() > 4096 {
                return Err(DocumentError::Invalid(
                    "character masks overlap or exceed vertex budget".into(),
                ));
            }
            Ok(shape::VertexMaskGroup {
                vertices,
                weight: g.weight,
            })
        })
        .collect()
}
pub(crate) fn one_edge(edges: Vec<EdgeId>) -> Result<EdgeId> {
    if edges.len() != 1 {
        return Err(DocumentError::Invalid(
            "character quad edit requires exactly one edge".into(),
        ));
    }
    Ok(edges[0])
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Plane {
    pub origin: [Scalar; 3],
    pub normal: [Scalar; 3],
}
impl Plane {
    fn compile(&self, p: &Program) -> Result<shape::SymmetryPlane> {
        Ok(shape::SymmetryPlane {
            origin: values(&self.origin, p)?,
            normal: values(&self.normal, p)?,
        })
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Symmetry {
    pub plane: Plane,
    pub tolerance: Scalar,
}
impl Symmetry {
    pub(crate) fn compile(&self, p: &Program) -> Result<shape::SymmetryConstraint> {
        Ok(shape::SymmetryConstraint {
            plane: self.plane.compile(p)?,
            tolerance: self.tolerance.evaluate(p)?,
        })
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Brush {
    Grab {
        offset: [Scalar; 3],
    },
    Inflate,
    Crease {
        center: [Scalar; 3],
        normal: [Scalar; 3],
    },
    Smooth,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Stroke {
    pub seed_index: u32,
    pub radius: Scalar,
    pub strength: Scalar,
    pub falloff: shape::Falloff,
    pub brush: Brush,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Params {
    MaskedTransform {
        center: [Scalar; 3],
        matrix: Box<[[Scalar; 3]; 3]>,
        offset: [Scalar; 3],
        radius: Scalar,
        falloff: shape::Falloff,
        symmetry: Option<Box<Symmetry>>,
    },
    VolumeRelax {
        iterations: u32,
        strength: Scalar,
        symmetry: Option<Box<Symmetry>>,
    },
    Symmetrize {
        plane: Plane,
        direction: shape::SymmetryDirection,
        tolerance: Scalar,
    },
    Sculpt {
        strokes: Vec<Stroke>,
        symmetry: Option<Box<Symmetry>>,
    },
}
impl Params {
    pub(crate) fn compile(&self, p: &Program) -> Result<shape::CharacterShapeParams> {
        let sym = |v: &Option<Box<Symmetry>>| v.as_ref().map(|s| s.compile(p)).transpose();
        Ok(match self {
            Self::MaskedTransform {
                center,
                matrix,
                offset,
                radius,
                falloff,
                symmetry,
            } => shape::CharacterShapeParams::MaskedTransform {
                center: values(center, p)?,
                matrix: [
                    values(&matrix[0], p)?,
                    values(&matrix[1], p)?,
                    values(&matrix[2], p)?,
                ],
                offset: values(offset, p)?,
                radius: radius.evaluate(p)?,
                falloff: *falloff,
                symmetry: sym(symmetry)?,
            },
            Self::VolumeRelax {
                iterations,
                strength,
                symmetry,
            } => shape::CharacterShapeParams::VolumeRelax {
                iterations: *iterations,
                strength: strength.evaluate(p)?,
                symmetry: sym(symmetry)?,
            },
            Self::Symmetrize {
                plane,
                direction,
                tolerance,
            } => shape::CharacterShapeParams::Symmetrize {
                plane: plane.compile(p)?,
                direction: *direction,
                tolerance: tolerance.evaluate(p)?,
            },
            Self::Sculpt { strokes, symmetry } => {
                if strokes.len() > 128 {
                    return Err(DocumentError::Invalid(
                        "sculpt program exceeds 128 strokes".into(),
                    ));
                }
                shape::CharacterShapeParams::Sculpt {
                    symmetry: sym(symmetry)?,
                    strokes: strokes
                        .iter()
                        .map(|s| {
                            Ok(shape::SculptStroke {
                                seed_index: s.seed_index,
                                radius: s.radius.evaluate(p)?,
                                strength: s.strength.evaluate(p)?,
                                falloff: s.falloff,
                                brush: match &s.brush {
                                    Brush::Grab { offset } => shape::SculptBrush::Grab {
                                        offset: values(offset, p)?,
                                    },
                                    Brush::Inflate => shape::SculptBrush::Inflate,
                                    Brush::Crease { center, normal } => {
                                        shape::SculptBrush::Crease {
                                            center: values(center, p)?,
                                            normal: values(normal, p)?,
                                        }
                                    }
                                    Brush::Smooth => shape::SculptBrush::Smooth,
                                },
                            })
                        })
                        .collect::<Result<_>>()?,
                }
            }
        })
    }
}
