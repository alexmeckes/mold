//! Operation plan, GPU construction recipes, and independent CPU reference evaluator.
use crate::{
    EdgeId, FaceId, IDENTITY, ModelError, PolyFace, PolyMesh, VertexId, invalid, unsupported,
    validate,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VertexPositionUpdate {
    pub vertex: VertexId,
    pub position: [f64; 3],
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PositionTerm {
    pub source: VertexId,
    pub weight: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PositionRecipe {
    pub vertex: VertexId,
    pub terms: Vec<PositionTerm>,
    pub matrix: [[f32; 3]; 3],
    pub offset: [f32; 3],
}

impl PositionRecipe {
    pub fn is_literal(&self) -> bool {
        self.terms.is_empty()
            && self.matrix == IDENTITY
            && self.offset.iter().all(|x| x.is_finite())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub enum CornerRecipe {
    Source {
        face: FaceId,
        corner: u32,
        vertex: VertexId,
    },
    Explicit {
        vertex: VertexId,
        uv: [f32; 2],
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub enum FaceConstruction {
    Corners,
    CapFromFace {
        source_face: FaceId,
        vertices: Vec<VertexId>,
    },
    SideFromEdge {
        source_face: FaceId,
        source_corner: u32,
        top_a: VertexId,
        top_b: VertexId,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FaceRecipe {
    pub face: FaceId,
    pub material: u32,
    pub corners: Vec<CornerRecipe>,
    pub construction: FaceConstruction,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OperationPlan {
    pub source: PolyMesh,
    pub topology: PolyMesh,
    /// A literal plan publishes each finite recipe offset with its original f32 bits.
    /// Ordinary affine plans retain the original multiply/add evaluation.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub literal_positions: bool,
    pub positions: Vec<PositionRecipe>,
    pub faces: Vec<FaceRecipe>,
    pub output_roles: BTreeMap<String, Vec<FaceId>>,
    pub vertex_roles: BTreeMap<String, Vec<VertexId>>,
    pub edge_roles: BTreeMap<String, Vec<EdgeId>>,
    pub provenance: BTreeMap<FaceId, Vec<FaceId>>,
}

pub(crate) fn copy_recipe(v: VertexId) -> PositionRecipe {
    PositionRecipe {
        vertex: v,
        terms: vec![PositionTerm {
            source: v,
            weight: 1.,
        }],
        matrix: IDENTITY,
        offset: [0.; 3],
    }
}

/// Independent CPU recipe oracle, used for planning checks and tests only.
pub fn evaluate_reference(plan: &OperationPlan) -> Result<PolyMesh, ModelError> {
    validate(&plan.source)?;
    evaluate_with_validated_source(plan)
}

pub(crate) fn evaluate_with_validated_source(plan: &OperationPlan) -> Result<PolyMesh, ModelError> {
    let positions_cover = plan.positions.len() == plan.topology.vertices.len()
        && (plan
            .positions
            .iter()
            .map(|r| r.vertex)
            .eq(plan.topology.vertices.keys().copied())
            || {
                let mut seen = HashSet::with_capacity(plan.positions.len());
                plan.positions.iter().all(|r| {
                    plan.topology.vertices.contains_key(&r.vertex) && seen.insert(r.vertex)
                })
            });
    if !positions_cover {
        return Err(invalid(
            "position recipes must cover every output vertex exactly once",
        ));
    }
    let faces_cover = plan.faces.len() == plan.topology.faces.len()
        && (plan
            .faces
            .iter()
            .map(|r| r.face)
            .eq(plan.topology.faces.keys().copied())
            || {
                let mut seen = HashSet::with_capacity(plan.faces.len());
                plan.faces
                    .iter()
                    .all(|r| plan.topology.faces.contains_key(&r.face) && seen.insert(r.face))
            });
    if !faces_cover {
        return Err(invalid(
            "face recipes must cover every output face exactly once",
        ));
    }
    let mut m = PolyMesh {
        game_attributes: plan.topology.game_attributes.clone(),
        vertices: BTreeMap::new(),
        faces: BTreeMap::new(),
        edges: plan.topology.edges.clone(),
        next_id: plan.topology.next_id,
    };
    for r in &plan.positions {
        if r.terms.len() > 64 {
            return Err(unsupported("position recipe term budget"));
        }
        if r.matrix
            .iter()
            .flatten()
            .chain(&r.offset)
            .any(|v| !v.is_finite())
            || r.terms.iter().any(|t| !t.weight.is_finite())
        {
            return Err(invalid("nonfinite position recipe coefficients"));
        }
        if plan.literal_positions {
            if !r.is_literal() {
                return Err(invalid(
                    "literal positions require finite offsets and unmodified constant recipes",
                ));
            }
            m.vertices.insert(r.vertex, r.offset);
            continue;
        }
        let mut p = [0f32; 3];
        for term in &r.terms {
            let input = plan
                .source
                .vertices
                .get(&term.source)
                .ok_or_else(|| invalid("missing position source"))?;
            for k in 0..3 {
                p[k] += input[k] * term.weight;
            }
        }
        let out = std::array::from_fn(|k| {
            let xy = r.matrix[k][0] * p[0] + r.matrix[k][1] * p[1];
            let xyz = xy + r.matrix[k][2] * p[2];
            xyz + r.offset[k]
        });
        m.vertices.insert(r.vertex, out);
    }
    for r in &plan.faces {
        let expected = &plan.topology.faces[&r.face];
        if expected.ring_ranges().is_err() || r.corners.len() != expected.vertices.len() {
            return Err(invalid("face recipe corner count mismatch"));
        }
        let (vertices, uvs) = match &r.construction {
            FaceConstruction::Corners => {
                let mut vertices = Vec::with_capacity(r.corners.len());
                let mut uv = Vec::with_capacity(r.corners.len());
                for c in &r.corners {
                    match c {
                        CornerRecipe::Source {
                            face,
                            corner,
                            vertex,
                        } => {
                            let sf = plan
                                .source
                                .faces
                                .get(face)
                                .ok_or_else(|| invalid("missing corner source"))?;
                            vertices.push(*vertex);
                            uv.push(
                                *sf.corner_uvs
                                    .get(*corner as usize)
                                    .ok_or_else(|| invalid("corner source range"))?,
                            );
                        }
                        CornerRecipe::Explicit { vertex, uv: u } => {
                            vertices.push(*vertex);
                            uv.push(*u);
                        }
                    }
                }
                (vertices, uv)
            }
            FaceConstruction::CapFromFace {
                source_face,
                vertices,
            } => (
                vertices.clone(),
                plan.source
                    .faces
                    .get(source_face)
                    .ok_or_else(|| invalid("missing cap source"))?
                    .corner_uvs
                    .clone(),
            ),
            FaceConstruction::SideFromEdge {
                source_face,
                source_corner,
                top_a,
                top_b,
            } => {
                let sf = plan
                    .source
                    .faces
                    .get(source_face)
                    .ok_or_else(|| invalid("missing wall source"))?;
                let k = *source_corner as usize;
                if k >= sf.vertices.len() {
                    return Err(invalid("wall corner range"));
                }
                (
                    vec![
                        sf.vertices[k],
                        sf.vertices[(k + 1) % sf.vertices.len()],
                        *top_b,
                        *top_a,
                    ],
                    vec![[0., 0.], [1., 0.], [1., 1.], [0., 1.]],
                )
            }
        };
        if vertices != expected.vertices
            || r.material != expected.material
            || uvs.len() != expected.corner_uvs.len()
            || uvs
                .iter()
                .zip(&expected.corner_uvs)
                .any(|(a, b)| a.map(f32::to_bits) != b.map(f32::to_bits))
        {
            return Err(invalid(
                "constructed face differs from planned IDs, corners, or material",
            ));
        }
        if vertices.iter().any(|v| !m.vertices.contains_key(v)) {
            return Err(invalid("face recipe references missing output vertex"));
        }
        m.faces.insert(
            r.face,
            PolyFace {
                quad_diagonal: expected.quad_diagonal,
                shading: expected.shading,
                vertices,
                corner_uvs: uvs,
                material: r.material,
                hole_starts: expected.hole_starts.clone(),
                hole_names: expected.hole_names.clone(),
            },
        );
    }
    validate(&m)?;
    Ok(m)
}
