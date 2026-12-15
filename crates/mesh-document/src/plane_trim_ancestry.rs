//! Plane-trim names follow identity or proven source-surface descendants.
//! Cap provenance is not a claim that a cap lies on any old named face.
use crate::{Content, EntityRef, Result};
use mesh_model::{FaceId, OperationPlan, PolyMesh, plane_trim::Params};
use std::collections::{BTreeMap, BTreeSet};
pub(crate) fn remap(
    content: &mut Content,
    output: &PolyMesh,
    plan: &OperationPlan,
    faces: &[FaceId],
    params: &Params,
) -> Result<()> {
    let requested = content
        .outputs
        .values()
        .chain(content.selections.values())
        .flat_map(|s| &s.entities)
        .filter_map(|r| {
            if let EntityRef::Edge(e) = r {
                Some(*e)
            } else {
                None
            }
        })
        .collect();
    let edges = crate::model(mesh_model::plane_trim::edge_descendants(
        plan, output, faces, params, &requested,
    ))?;
    let selected = faces.iter().copied().collect::<BTreeSet<_>>();
    let caps = plan
        .output_roles
        .get("caps")
        .into_iter()
        .flatten()
        .copied()
        .collect::<BTreeSet<_>>();
    let mut descendants = BTreeMap::<FaceId, Vec<FaceId>>::new();
    for id in plan.source.faces.keys() {
        if output.faces.contains_key(id) {
            descendants.insert(*id, vec![*id]);
        }
    }
    for (child, parents) in &plan.provenance {
        if !output.faces.contains_key(child)
            || plan.source.faces.contains_key(child)
            || caps.contains(child)
        {
            continue;
        }
        let [parent] = parents.as_slice() else {
            continue;
        };
        // An old surviving record maps only to itself. A removed face may map
        // only to its own selected physical fragments, never coordinate matches.
        if selected.contains(parent) && !output.faces.contains_key(parent) {
            descendants.entry(*parent).or_default().push(*child);
        }
    }
    for selection in content
        .outputs
        .values_mut()
        .chain(content.selections.values_mut())
    {
        selection.entities = selection
            .entities
            .iter()
            .flat_map(|r| match r {
                EntityRef::Face(f) => descendants
                    .get(f)
                    .into_iter()
                    .flatten()
                    .copied()
                    .map(EntityRef::Face)
                    .collect::<Vec<_>>(),
                EntityRef::Edge(e) => edges
                    .get(e)
                    .into_iter()
                    .flatten()
                    .copied()
                    .map(EntityRef::Edge)
                    .collect(),
                EntityRef::Vertex(v) => {
                    if output.vertices.contains_key(v) {
                        vec![EntityRef::Vertex(*v)]
                    } else {
                        vec![]
                    }
                }
            })
            .collect();
    }
    Ok(())
}
