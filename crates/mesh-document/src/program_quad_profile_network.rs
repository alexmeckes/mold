//! Local explicit channel profiles with independently resolved face and graph targets.
use crate::{
    Content, DocumentError, EntityKind, EntityRef, Result, SelectionOperation,
    program::{Edit, Program, Scalar, Target, failure},
};
use serde::{Deserialize, Serialize};
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Station<T, S> {
    pub vertex: T,
    pub width: S,
    pub floor_width: S,
    pub depth: S,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Params<T, S> {
    pub width: S,
    pub floor_width: S,
    pub depth: S,
    pub support: Vec<S>,
    pub max_displacement: S,
    pub stations: Vec<Station<T, S>>,
    pub cap: mesh_model::quad_profile_network::Cap<S>,
}
pub type SelectionParams = Params<String, f64>;
pub type ProgramParams = Params<Target, Scalar>;

pub(crate) fn compile(params: &ProgramParams, p: &Program) -> Result<SelectionParams> {
    if params.support.len() > 8 {
        return Err(failure(
            None,
            "quad profile network requires at most eight support fractions",
        ));
    }
    Ok(SelectionParams {
        width: params.width.evaluate_f64(p)?,
        floor_width: params.floor_width.evaluate_f64(p)?,
        depth: params.depth.evaluate_f64(p)?,
        support: params
            .support
            .iter()
            .map(|v| v.evaluate_f64(p))
            .collect::<Result<_>>()?,
        max_displacement: params.max_displacement.evaluate_f64(p)?,
        stations: params
            .stations
            .iter()
            .map(|s| {
                Ok(Station {
                    vertex: String::new(),
                    width: s.width.evaluate_f64(p)?,
                    floor_width: s.floor_width.evaluate_f64(p)?,
                    depth: s.depth.evaluate_f64(p)?,
                })
            })
            .collect::<Result<_>>()?,
        cap: match &params.cap {
            mesh_model::quad_profile_network::Cap::Square => {
                mesh_model::quad_profile_network::Cap::Square
            }
            mesh_model::quad_profile_network::Cap::Chamfer => {
                mesh_model::quad_profile_network::Cap::Chamfer
            }
            mesh_model::quad_profile_network::Cap::Rounded { segments } => {
                mesh_model::quad_profile_network::Cap::Rounded {
                    segments: *segments,
                }
            }
            mesh_model::quad_profile_network::Cap::Taper { length } => {
                mesh_model::quad_profile_network::Cap::Taper {
                    length: length.evaluate_f64(p)?,
                }
            }
        },
    })
}
pub(crate) fn resolve_graph(name: &str, c: &Content) -> Result<Vec<mesh_model::EdgeId>> {
    let selected = crate::resolve(c, name)?;
    selected
        .entities
        .iter()
        .map(|entity| match entity {
            EntityRef::Edge(edge) => Ok(*edge),
            _ => Err(DocumentError::Invalid(
                "quad profile network requires an edge selection".into(),
            )),
        })
        .collect()
}
pub(crate) fn validate_targets(edit: &Edit, target: &Target) -> Result<()> {
    if matches!(edit, Edit::QuadProfileNetwork { .. })
        && (target.entity_kind != EntityKind::Face
            || target.min_count < 1
            || target.max_count > 256)
    {
        return Err(failure(
            None,
            "quad profile network requires count-checked 1..256 local faces",
        ));
    }
    Ok(())
}
pub(crate) fn dependencies(edit: &Edit) -> Result<Vec<&Target>> {
    if let Edit::QuadProfileNetwork { graph, params } = edit {
        if graph.entity_kind != EntityKind::Edge || graph.min_count < 1 || graph.max_count > 32 {
            return Err(failure(
                None,
                "quad profile network requires count-checked 1..32 graph edges",
            ));
        }
        let mut result = vec![graph];
        if params.stations.len() > 33 {
            return Err(failure(
                None,
                "quad profile network requires at most 33 stations",
            ));
        }
        for station in &params.stations {
            let target = &station.vertex;
            if target.entity_kind != EntityKind::Vertex
                || target.min_count != 1
                || target.max_count != 1
            {
                return Err(failure(
                    None,
                    "network stations require an exactly-one-vertex target",
                ));
            }
            result.push(target);
        }
        Ok(result)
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
    if let (
        Edit::QuadProfileNetwork { graph, params },
        SelectionOperation::QuadProfileNetwork {
            graph: out,
            params: compiled,
        },
    ) = (edit, compiled)
    {
        let selection = graph.resolve(c, step)?;
        let name = format!("quad_network:{step}:graph");
        c.selections.insert(name.clone(), selection);
        *out = name;
        for (i, (station, result)) in params
            .stations
            .iter()
            .zip(&mut compiled.stations)
            .enumerate()
        {
            let selected = station.vertex.resolve(c, step)?;
            let name = format!("quad_network:{step}:station:{i}");
            c.selections.insert(name.clone(), selected);
            result.vertex = name;
        }
    }
    Ok(())
}
impl SelectionParams {
    pub(crate) fn resolve(
        &self,
        c: &Content,
    ) -> Result<mesh_model::quad_profile_network::Params<f64>> {
        Ok(mesh_model::quad_profile_network::Params {
            width: self.width,
            floor_width: self.floor_width,
            depth: self.depth,
            support: self.support.clone(),
            max_displacement: self.max_displacement,
            cap: self.cap.clone(),
            stations: self
                .stations
                .iter()
                .map(|s| {
                    let selected = crate::resolve(c, &s.vertex)?;
                    let [EntityRef::Vertex(vertex)] = selected.entities.as_slice() else {
                        return Err(DocumentError::Invalid(
                            "network station requires exactly one vertex".into(),
                        ));
                    };
                    Ok(mesh_model::quad_profile_network::Station {
                        vertex: *vertex,
                        width: s.width,
                        floor_width: s.floor_width,
                        depth: s.depth,
                    })
                })
                .collect::<Result<_>>()?,
        })
    }
}
#[cfg(test)]
pub(crate) mod tests;
