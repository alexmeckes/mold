//! Blended networks reuse section controls with independently bounded tree targets.
pub(crate) use crate::program_quad_profile_network_curved::compile;
pub use crate::program_quad_profile_network_curved::{ProgramParams, SelectionParams};
use crate::{
    Content, Result, SelectionOperation,
    program::{Edit, Target},
};
fn base(edit: &Edit) -> Option<Edit> {
    if let Edit::QuadProfileNetworkBlended { graph, params } = edit {
        Some(Edit::QuadProfileNetworkRefined {
            graph: graph.clone(),
            params: params.refined.clone(),
        })
    } else {
        None
    }
}
pub(crate) fn validate_targets(edit: &Edit, target: &Target) -> Result<()> {
    if let Some(base) = base(edit) {
        crate::program_quad_profile_network_refined::validate_targets(&base, target)?;
    }
    Ok(())
}
pub(crate) fn dependencies(edit: &Edit) -> Result<Vec<&Target>> {
    if let Edit::QuadProfileNetworkBlended { graph, params } = edit {
        // Apply the shared bounds before returning references into the original edit.
        crate::program_quad_profile_network_refined::dependencies(&base(edit).unwrap())?;
        Ok(std::iter::once(graph)
            .chain(params.refined.profile.stations.iter().map(|s| &s.vertex))
            .collect())
    } else {
        Ok(vec![])
    }
}
pub(crate) fn bind(
    edit: &Edit,
    compiled: &mut SelectionOperation,
    c: &mut Content,
    step: &str,
) -> Result<()> {
    if let (Some(base), SelectionOperation::QuadProfileNetworkBlended { graph, params }) =
        (base(edit), compiled)
    {
        let mut out = SelectionOperation::QuadProfileNetworkRefined {
            graph: graph.clone(),
            params: params.refined.clone(),
        };
        crate::program_quad_profile_network_refined::bind(&base, &mut out, c, step)?;
        if let SelectionOperation::QuadProfileNetworkRefined {
            graph: g,
            params: p,
        } = out
        {
            *graph = g;
            params.refined = p;
        }
    }
    Ok(())
}
