//! Named, separately count-checked boundary holes for one planar ordinary cap.
use crate::{
    Content, EntityKind, Result, SelectionOperation,
    program::{Edit, Target, failure},
};
use serde::{Deserialize, Serialize};
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Hole {
    pub name: String,
    pub target: Target,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SelectionHole {
    pub name: String,
    pub selection: String,
}
pub(crate) fn dependencies<'a>(edit: &'a Edit, outer: &Target) -> Result<Vec<&'a Target>> {
    let Edit::CapBoundaryRegion { holes, .. } = edit else {
        return Ok(vec![]);
    };
    let rim =
        |t: &Target| t.entity_kind == EntityKind::Edge && t.min_count >= 3 && t.max_count <= 64;
    if !rim(outer) {
        return Err(failure(
            None,
            "planar cap requires a count-checked 3..64 edge outer target",
        ));
    }
    if holes.len() > 8 {
        return Err(failure(
            None,
            "planar cap supports at most eight named holes",
        ));
    }
    let mut names = std::collections::BTreeSet::new();
    for h in holes {
        if !rim(&h.target) {
            return Err(failure(
                None,
                "each cap hole requires a separate count-checked 3..64 edge target",
            ));
        }
        if h.name.is_empty()
            || h.name.len() > 64
            || !h
                .name
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"_.-".contains(&c))
            || !names.insert(&h.name)
        {
            return Err(failure(
                None,
                "cap hole names must be unique ASCII alphanumeric/_.- strings of 1..64 bytes",
            ));
        }
    }
    Ok(holes.iter().map(|h| &h.target).collect())
}
pub(crate) fn bind(
    edit: &Edit,
    compiled: &mut SelectionOperation,
    c: &mut Content,
    step: &str,
) -> Result<()> {
    let (
        Edit::CapBoundaryRegion { holes, .. },
        SelectionOperation::CapBoundaryRegion {
            holes: resolved, ..
        },
    ) = (edit, compiled)
    else {
        return Ok(());
    };
    for (i, h) in holes.iter().enumerate() {
        let selection = format!("cap_boundary_region:hole:{i}:{step}");
        let selected = h.target.resolve(c, step)?;
        c.selections.insert(selection.clone(), selected);
        resolved.push(SelectionHole {
            name: h.name.clone(),
            selection,
        });
    }
    Ok(())
}
pub(crate) fn resolve_holes(
    c: &Content,
    holes: &[SelectionHole],
) -> Result<Vec<mesh_model::cap_boundary_region::NamedHole>> {
    if holes.len() > 8 {
        return Err(crate::DocumentError::Invalid(
            "planar cap supports at most eight named holes".into(),
        ));
    }
    holes
        .iter()
        .map(|h| {
            Ok(mesh_model::cap_boundary_region::NamedHole {
                name: h.name.clone(),
                edges: crate::resolve(c, &h.selection)?
                    .entities
                    .into_iter()
                    .map(|r| match r {
                        crate::EntityRef::Edge(edge) => Ok(edge),
                        _ => Err(crate::DocumentError::Invalid(
                            "cap hole selection requires only edges".into(),
                        )),
                    })
                    .collect::<Result<_>>()?,
            })
        })
        .collect()
}
