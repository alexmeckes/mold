//! Shared bounded semantic target resolution for interactive edits and regeneration.
use crate::{
    Content, DocumentError, EntityKind, EntityRef, Result, RevisionRef,
    program::{Source, Target},
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Resolve within an explicit content snapshot. Returned IDs are scoped to that snapshot.
pub fn resolve(content: &Content, target: &Target) -> Result<crate::Selection> {
    target.resolve(content, "inspect_target")
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct TargetResolution {
    pub source: Source,
    pub candidates: Vec<RevisionRef>,
    pub candidate_count: usize,
    pub entity_kind: EntityKind,
    pub min_count: usize,
    pub max_count: usize,
    pub document_id: String,
    pub revision: u64,
}
fn invalid(message: &str) -> DocumentError {
    DocumentError::Invalid(message.into())
}
pub(crate) fn validate_structure(target: &Target) -> Result<()> {
    fn visit(t: &Target, depth: usize, nodes: &mut usize) -> Result<()> {
        *nodes += 1;
        if depth > 16 || *nodes > 256 {
            return Err(invalid("target composition exceeds depth 16 or 256 nodes"));
        }
        if t.min_count == 0 || t.min_count > t.max_count || t.max_count > 100_000 {
            return Err(invalid(
                "target count must satisfy 1 <= min <= max <= 100000",
            ));
        }
        match &t.source {
            Source::AdjacentFaces { target, hops } => {
                if !(1..=16).contains(hops) {
                    return Err(invalid("adjacent faces requires 1..16 hops"));
                }
                visit(target, depth + 1, nodes)?;
            }
            Source::BoundaryEdges { target }
            | Source::Edges { target }
            | Source::Vertices { target } => visit(target, depth + 1, nodes)?,
            Source::Union { targets } | Source::Intersection { targets } => {
                if !(2..=32).contains(&targets.len()) {
                    return Err(invalid("target set operation requires 2..32 operands"));
                }
                for child in targets {
                    if child.entity_kind != t.entity_kind {
                        return Err(invalid("set operands must have the required entity kind"));
                    }
                    visit(child, depth + 1, nodes)?;
                }
            }
            Source::Difference { target, exclude } => {
                if target.entity_kind != t.entity_kind || exclude.entity_kind != t.entity_kind {
                    return Err(invalid(
                        "difference operands must have the required entity kind",
                    ));
                }
                visit(target, depth + 1, nodes)?;
                visit(exclude, depth + 1, nodes)?;
            }
            _ => {}
        }
        Ok(())
    }
    visit(target, 0, &mut 0)
}
pub(crate) fn resolve_source(c: &Content, source: &Source, step: &str) -> Result<Vec<EntityRef>> {
    let set = |target: &Target| -> Result<BTreeSet<EntityRef>> {
        Ok(target
            .resolve_inner(c, step)?
            .entities
            .into_iter()
            .collect())
    };
    let result = match source {
        Source::Union { targets } | Source::Intersection { targets } => {
            let mut result = set(&targets[0])?;
            for target in &targets[1..] {
                let other = set(target)?;
                result = if matches!(source, Source::Union { .. }) {
                    result.union(&other).copied().collect()
                } else {
                    result.intersection(&other).copied().collect()
                };
            }
            result
        }
        Source::Difference { target, exclude } => {
            set(target)?.difference(&set(exclude)?).copied().collect()
        }
        Source::BoundaryEdges { target }
        | Source::Edges { target }
        | Source::Vertices { target }
        | Source::AdjacentFaces { target, .. } => {
            if target.entity_kind != EntityKind::Face {
                return Err(invalid("face projection requires a face target"));
            }
            let mut faces: BTreeSet<_> = set(target)?
                .into_iter()
                .map(|e| {
                    if let EntityRef::Face(id) = e {
                        Ok(id)
                    } else {
                        Err(invalid("face projection resolved a non-face"))
                    }
                })
                .collect::<Result<_>>()?;
            let mut incidence = BTreeMap::new();
            for (id, face) in &c.mesh.faces {
                for ring in crate::model(face.rings())? {
                    for i in 0..ring.len() {
                        let mut pair = [ring[i], ring[(i + 1) % ring.len()]];
                        pair.sort();
                        incidence
                            .entry(pair)
                            .or_insert_with(BTreeSet::new)
                            .insert(*id);
                    }
                }
            }
            if let Source::AdjacentFaces { hops, .. } = source {
                for _ in 0..*hops {
                    let mut next = faces.clone();
                    for adjacent in incidence.values() {
                        if !adjacent.is_disjoint(&faces) {
                            next.extend(adjacent);
                        }
                    }
                    if next.len() > 100_000 {
                        return Err(invalid("target expansion exceeds 100000 entities"));
                    }
                    faces = next;
                }
                faces.into_iter().map(EntityRef::Face).collect()
            } else if matches!(source, Source::Vertices { .. }) {
                let mut vertices = BTreeSet::new();
                for id in faces {
                    for ring in crate::model(c.mesh.faces[&id].rings())? {
                        vertices.extend(ring);
                    }
                }
                vertices.into_iter().map(EntityRef::Vertex).collect()
            } else {
                c.mesh
                    .edges
                    .iter()
                    .filter_map(|(id, edge)| {
                        let mut pair = edge.vertices;
                        pair.sort();
                        let count = incidence
                            .get(&pair)
                            .map_or(0, |ids| ids.intersection(&faces).count());
                        (count > 0
                            && (!matches!(source, Source::BoundaryEdges { .. }) || count == 1))
                            .then_some(EntityRef::Edge(*id))
                    })
                    .collect()
            }
        }
        _ => return Err(invalid("unsupported composite target source")),
    };
    if result.len() > 100_000 {
        return Err(invalid("target expansion exceeds 100000 entities"));
    }
    Ok(result.into_iter().collect())
}
