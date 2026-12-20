//! Operation plan, GPU construction recipes, and independent CPU reference evaluator.
use crate::fast_hash::{self, FastHashSet};
use crate::{
    EdgeId, FaceId, IDENTITY, ModelError, PolyFace, PolyMesh, VertexId, invalid, unsupported,
    validate,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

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
    /// Opt-in flag for open self-intersecting card meshes (alpha-cutout hair/foliage cards)
    /// loaded via `GameOperation::LoadMesh { allow_self_intersections: true }`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub allow_self_intersections: bool,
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
    if plan.allow_self_intersections {
        crate::validate_topology(&plan.source)?;
    } else {
        validate(&plan.source)?;
    }
    evaluate_with_validated_source(plan)
}

enum VertexPresence {
    Flat { min_id: u64, present: Vec<bool> },
    Set(FastHashSet<VertexId>),
}

impl VertexPresence {
    fn new(vertices: &BTreeMap<VertexId, [f32; 3]>) -> Self {
        let count = vertices.len();
        if count == 0 {
            return Self::Flat {
                min_id: 0,
                present: Vec::new(),
            };
        }
        let min_id = vertices.first_key_value().unwrap().0.0;
        let max_id = vertices.last_key_value().unwrap().0.0;
        let span = max_id - min_id;
        let limit = (count.max(64) as u64).saturating_mul(4);
        if span <= limit {
            Self::Flat {
                min_id,
                present: vec![false; (span as usize) + 1],
            }
        } else {
            Self::Set(fast_hash::set_with_capacity(count))
        }
    }

    #[inline]
    fn insert(&mut self, id: VertexId) {
        match self {
            Self::Flat { min_id, present } => {
                if let Some(offset) = id.0.checked_sub(*min_id)
                    && let Some(slot) = present.get_mut(offset as usize)
                {
                    *slot = true;
                }
            }
            Self::Set(set) => {
                set.insert(id);
            }
        }
    }

    #[inline]
    fn contains(&self, id: VertexId) -> bool {
        match self {
            Self::Flat { min_id, present } => {
                id.0.checked_sub(*min_id)
                    .and_then(|offset| present.get(offset as usize))
                    .copied()
                    .unwrap_or(false)
            }
            Self::Set(set) => set.contains(&id),
        }
    }
}

pub(crate) fn evaluate_with_validated_source(plan: &OperationPlan) -> Result<PolyMesh, ModelError> {
    let positions_cover = plan.positions.len() == plan.topology.vertices.len()
        && (plan
            .positions
            .iter()
            .map(|r| r.vertex)
            .eq(plan.topology.vertices.keys().copied())
            || {
                let mut seen = fast_hash::set_with_capacity(plan.positions.len());
                plan.positions.iter().all(|r| {
                    plan.topology.vertices.contains_key(&r.vertex) && seen.insert(r.vertex)
                })
            });
    if !positions_cover {
        return Err(invalid(
            "position recipes must cover every output vertex exactly once",
        ));
    }
    let faces_aligned = plan.faces.len() == plan.topology.faces.len()
        && plan
            .faces
            .iter()
            .map(|r| r.face)
            .eq(plan.topology.faces.keys().copied());
    let faces_cover = faces_aligned
        || (plan.faces.len() == plan.topology.faces.len() && {
            let mut seen = fast_hash::set_with_capacity(plan.faces.len());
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
    let mut vertex_present = VertexPresence::new(&plan.topology.vertices);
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
            vertex_present.insert(r.vertex);
            continue;
        }
        let out = if r.terms.is_empty() && r.matrix == IDENTITY {
            r.offset.map(|x| 0.0f32 + x)
        } else {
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
            std::array::from_fn(|k| {
                let xy = r.matrix[k][0] * p[0] + r.matrix[k][1] * p[1];
                let xyz = xy + r.matrix[k][2] * p[2];
                xyz + r.offset[k]
            })
        };
        m.vertices.insert(r.vertex, out);
        vertex_present.insert(r.vertex);
    }
    let mut evaluate_face = |r: &FaceRecipe, expected: &PolyFace| -> Result<(), ModelError> {
        if !expected.has_valid_rings() || r.corners.len() != expected.vertices.len() {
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
        if vertices.iter().any(|&v| !vertex_present.contains(v)) {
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
        Ok(())
    };
    if faces_aligned {
        for (r, expected) in plan.faces.iter().zip(plan.topology.faces.values()) {
            evaluate_face(r, expected)?;
        }
    } else {
        for r in &plan.faces {
            evaluate_face(r, &plan.topology.faces[&r.face])?;
        }
    }
    if plan.allow_self_intersections {
        crate::validate_topology(&m)?;
    } else {
        validate(&m)?;
    }
    Ok(m)
}
