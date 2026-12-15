//! Explicit seam targets and authored f64 planes for axis-aligned mirror welding.
use crate::{
    Content, EntityKind, Result, SelectionOperation,
    program::{Edit, Program, Scalar, Target, failure},
};
use serde::{Deserialize, Serialize};
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Params {
    pub axis: mesh_model::mirror_weld::Axis,
    pub offset: Scalar,
    pub side: mesh_model::mirror_weld::Side,
}
impl Params {
    pub(crate) fn compile(&self, p: &Program) -> Result<mesh_model::mirror_weld::Params> {
        Ok(mesh_model::mirror_weld::Params {
            axis: self.axis,
            offset: self.offset.evaluate_f64(p)?,
            side: self.side,
        })
    }
}
pub(crate) fn dependencies<'a>(edit: &'a Edit, primary: &Target) -> Result<Vec<&'a Target>> {
    let Edit::MirrorWeld { seam, .. } = edit else {
        return Ok(vec![]);
    };
    if primary.entity_kind != EntityKind::Face || primary.min_count < 1 || primary.max_count > 4096
    {
        return Err(failure(
            None,
            "mirror weld requires count-checked 1..4096 faces from one complete component",
        ));
    }
    if seam.entity_kind != EntityKind::Edge || seam.min_count < 3 || seam.max_count > 64 {
        return Err(failure(
            None,
            "mirror weld requires a separately count-checked 3..64 edge seam target",
        ));
    }
    Ok(vec![seam])
}
pub(crate) fn bind(
    edit: &Edit,
    compiled: &mut SelectionOperation,
    c: &mut Content,
    step: &str,
) -> Result<()> {
    let (Edit::MirrorWeld { seam, .. }, SelectionOperation::MirrorWeld { seam: resolved, .. }) =
        (edit, compiled)
    else {
        return Ok(());
    };
    let selected = seam.resolve(c, step)?;
    let name = format!("mirror_weld:seam:{step}");
    c.selections.insert(name.clone(), selected);
    *resolved = name;
    Ok(())
}
pub(crate) fn resolve_seam(c: &Content, name: &str) -> Result<Vec<mesh_model::EdgeId>> {
    crate::resolve(c, name)?
        .entities
        .into_iter()
        .map(|r| match r {
            crate::EntityRef::Edge(edge) => Ok(edge),
            _ => Err(crate::DocumentError::Invalid(
                "mirror weld seam requires only edges".into(),
            )),
        })
        .collect()
}
