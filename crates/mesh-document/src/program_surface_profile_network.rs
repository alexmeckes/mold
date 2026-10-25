//! Direction-chart surface profiles retain semantic graph and station targets.
use crate::{
    Content, Result, SelectionOperation,
    program::{Edit, Program, Scalar, Target},
};
use serde::{Deserialize, Serialize};
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Params<T, S> {
    pub profile: crate::program_quad_profile_network_extended::Params<T, S>,
    pub direction: [S; 3],
    pub max_normal_angle_degrees: S,
    pub max_source_deviation: S,
}
pub type SelectionParams = Params<String, f64>;
pub type ProgramParams = Params<Target, Scalar>;
pub(crate) fn compile(params: &ProgramParams, p: &Program) -> Result<SelectionParams> {
    Ok(SelectionParams {
        profile: crate::program_quad_profile_network_extended::compile(&params.profile, p)?,
        direction: [
            params.direction[0].evaluate_f64(p)?,
            params.direction[1].evaluate_f64(p)?,
            params.direction[2].evaluate_f64(p)?,
        ],
        max_normal_angle_degrees: params.max_normal_angle_degrees.evaluate_f64(p)?,
        max_source_deviation: params.max_source_deviation.evaluate_f64(p)?,
    })
}
impl SelectionParams {
    pub(crate) fn resolve(
        &self,
        c: &Content,
    ) -> Result<mesh_model::surface_profile_network::Params> {
        Ok(mesh_model::surface_profile_network::Params {
            profile: self.profile.resolve(c)?,
            direction: self.direction,
            max_normal_angle_degrees: self.max_normal_angle_degrees,
            max_source_deviation: self.max_source_deviation,
        })
    }
}
fn base(edit: &Edit) -> Option<Edit> {
    if let Edit::SurfaceProfileNetwork { graph, params } = edit {
        Some(Edit::QuadProfileNetworkExtended {
            graph: graph.clone(),
            params: Box::new(params.profile.clone()),
        })
    } else {
        None
    }
}
pub(crate) fn validate_targets(edit: &Edit, target: &Target) -> Result<()> {
    if let Some(base) = base(edit) {
        crate::program_quad_profile_network_extended::validate_targets(&base, target)?;
    }
    Ok(())
}
pub(crate) fn dependencies(edit: &Edit) -> Result<Vec<&Target>> {
    if let Edit::SurfaceProfileNetwork { graph, params } = edit {
        crate::program_quad_profile_network_extended::dependencies(&base(edit).unwrap())?;
        Ok(std::iter::once(graph)
            .chain(
                params
                    .profile
                    .section
                    .refined
                    .profile
                    .stations
                    .iter()
                    .map(|s| &s.vertex),
            )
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
    if let (Some(base), SelectionOperation::SurfaceProfileNetwork { graph, params }) =
        (base(edit), compiled)
    {
        let mut out = SelectionOperation::QuadProfileNetworkExtended {
            graph: graph.clone(),
            params: params.profile.clone(),
        };
        crate::program_quad_profile_network_extended::bind(&base, &mut out, c, step)?;
        if let SelectionOperation::QuadProfileNetworkExtended {
            graph: g,
            params: p,
        } = out
        {
            *graph = g;
            params.profile = p;
        }
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    pub(crate) fn direct_params() -> serde_json::Value {
        serde_json::json!({"profile":{"section":crate::program_quad_profile_network_curved::tests::direct_params(),"shoulder_spacing":[]},"direction":[0.,0.,1.],"max_normal_angle_degrees":45.,"max_source_deviation":0.05})
    }
    pub(crate) fn variant_program() -> Program {
        let mut value = serde_json::to_value(
            crate::program_quad_profile_network_extended::tests::variant_program(),
        )
        .unwrap();
        let op =
            &mut value["steps"].as_array_mut().unwrap().last_mut().unwrap()["action"]["operation"];
        op["kind"] = serde_json::json!("surface_profile_network");
        let profile = op["params"].take();
        op["params"] = serde_json::json!({"profile":profile,"direction":[0.,0.,1.],"max_normal_angle_degrees":45.,"max_source_deviation":0.05});
        value["parameters"]["width"] = serde_json::json!({"value":0.3125,"min":0.25,"max":1.0});
        let mut rib = value["steps"].as_array_mut().unwrap().pop().unwrap();
        rib["action"]["operation"]["params"]["profile"]["section"]["refined"]["profile"]["width"] =
            serde_json::json!({"parameter":"width"});
        rib["action"]["target"] = serde_json::json!({"source":{"kind":"query","query":{"kind":"face_bounds","min":[-4.001,-4.001,-0.001],"max":[4.001,4.001,0.001],"mode":"contained"}},"entity_kind":"face","min_count":64,"max_count":64});
        rib["action"]["operation"]["graph"] = serde_json::json!({"source":{"kind":"query","query":{"kind":"edge_bounds","min":[-0.001,-0.001,-0.001],"max":[0.001,1.001,0.001],"mode":"contained"}},"entity_kind":"edge","min_count":1,"max_count":1});
        value["steps"] = serde_json::json!([{"name":"source","action":{"kind":"game_surface","surface":{"kind":"grid","size":[8,8],"divisions":[8,8]},"origin":[0,0,0],"material":3}},rib]);
        serde_json::from_value(value).unwrap()
    }
    struct Reference;
    impl crate::Executor for Reference {
        fn backend_name(&self) -> &str {
            "test-reference"
        }
        fn execute(
            &mut self,
            plan: &mesh_model::OperationPlan,
        ) -> std::result::Result<mesh_model::PolyMesh, String> {
            mesh_model::evaluate_reference(plan).map_err(|e| e.to_string())
        }
    }
    #[test]
    fn surface_profile_targets_and_f64_controls() {
        let p = variant_program();
        let crate::program::Action::Edit {
            target,
            operation: mut edit,
        } = p.steps.last().unwrap().action.clone()
        else {
            unreachable!()
        };
        let Edit::SurfaceProfileNetwork { params, .. } = &mut edit else {
            unreachable!()
        };
        let precise = 0.100000000000123_f64;
        params.direction[0] = Scalar::Literal(precise);
        params.max_source_deviation = Scalar::Literal(precise);
        params.max_normal_angle_degrees = Scalar::Literal(45.0000000000123);
        params.profile.shoulder_spacing = vec![Scalar::Literal(precise)];
        let roundtrip: ProgramParams =
            serde_json::from_str(&serde_json::to_string(params).unwrap()).unwrap();
        let out = compile(&roundtrip, &p).unwrap();
        assert_eq!(out.direction[0].to_bits(), precise.to_bits());
        assert_eq!(
            out.max_normal_angle_degrees.to_bits(),
            45.0000000000123_f64.to_bits()
        );
        assert_eq!(out.max_source_deviation.to_bits(), precise.to_bits());
        assert_eq!(out.profile.shoulder_spacing[0].to_bits(), precise.to_bits());
        assert!(validate_targets(&edit, &target).is_ok());
        if let Edit::SurfaceProfileNetwork { graph, params } = &mut edit {
            params.profile.section.refined.profile.stations.push(serde_json::from_value(serde_json::json!({"vertex":{"source":{"kind":"query","query":{"kind":"vertex_bounds","min":[0,0,0],"max":[0,0,0]}},"entity_kind":"vertex","min_count":1,"max_count":1},"width":0.1,"floor_width":0.05,"depth":-0.1})).unwrap());
            graph.max_count = 33;
        }
        assert!(dependencies(&edit).is_err());
        if let Edit::SurfaceProfileNetwork { graph, params } = &mut edit {
            graph.max_count = 32;
            params.profile.section.refined.profile.stations[0]
                .vertex
                .max_count = 2;
        }
        assert!(dependencies(&edit).is_err());
        if let Edit::SurfaceProfileNetwork { params, .. } = &mut edit {
            params.profile.section.refined.profile.stations[0]
                .vertex
                .max_count = 1;
        }
        assert_eq!(dependencies(&edit).unwrap().len(), 2);
    }
    #[test]
    fn surface_profile_program_preview_replay_native_regeneration_and_rollback() {
        let mut doc = crate::Document::new(mesh_model::PolyMesh::default()).unwrap();
        let mut program = variant_program();
        let crate::program::Action::Edit {
            operation: Edit::SurfaceProfileNetwork { params, .. },
            ..
        } = &mut program.steps.last_mut().unwrap().action
        else {
            unreachable!()
        };
        params.profile.section.refined.profile.stations.push(serde_json::from_value(serde_json::json!({"vertex":{"source":{"kind":"query","query":{"kind":"vertex_bounds","min":[0,0,0],"max":[0,0,0]}},"entity_kind":"vertex","min_count":1,"max_count":1},"width":0.3125,"floor_width":0.25,"depth":0.25})).unwrap());
        let command = crate::Command::DefineProgram { program };
        let before = doc.content().clone();
        let prepared = doc
            .prepare_commands("profile", vec![command.clone()], &mut Reference)
            .unwrap();
        assert_eq!(doc.content(), &before);
        doc.commit(prepared).unwrap();
        assert!(
            doc.apply_commands("profile", vec![command], &mut Reference)
                .unwrap()
                .replayed
        );
        assert!(!doc.resolve_selection("$rib.walls").unwrap().is_empty());
        let mut reopened = crate::Document::from_json(&doc.to_json().unwrap()).unwrap();
        for d in [&mut doc, &mut reopened] {
            d.apply_commands(
                "regenerate",
                vec![crate::Command::SetParameters {
                    values: [("end_pole".into(), 0.5)].into(),
                }],
                &mut Reference,
            )
            .unwrap();
        }
        assert_eq!(doc.content(), reopened.content());
        let before = doc.content().clone();
        let rev = doc.revision();
        assert!(
            doc.apply_commands(
                "invalid",
                vec![crate::Command::SetParameters {
                    values: [("width".into(), 1.)].into()
                }],
                &mut Reference
            )
            .is_err()
        );
        assert_eq!(doc.content(), &before);
        assert_eq!(doc.revision(), rev);
        doc.undo().unwrap();
        doc.redo().unwrap();
        assert_eq!(doc.content(), &before);
    }
    #[test]
    fn surface_profile_named_selection_resolves_graph_atomically() {
        let mut p = variant_program();
        let step = p.steps.pop().unwrap();
        let crate::program::Action::Edit {
            target,
            operation: Edit::SurfaceProfileNetwork { graph, params },
        } = step.action
        else {
            unreachable!()
        };
        let mut doc = crate::Document::new(mesh_model::PolyMesh::default()).unwrap();
        doc.apply_commands(
            "source",
            vec![
                crate::Command::DefineProgram { program: p.clone() },
                crate::Command::BakeProgram {},
            ],
            &mut Reference,
        )
        .unwrap();
        let face_selection = target.resolve(doc.content(), "rib").unwrap();
        let edge_selection = graph.resolve(doc.content(), "rib").unwrap();
        doc.apply_commands(
            "names",
            vec![
                crate::Command::SetSelection {
                    name: "patch".into(),
                    selection: face_selection,
                },
                crate::Command::SetSelection {
                    name: "graph".into(),
                    selection: edge_selection,
                },
            ],
            &mut Reference,
        )
        .unwrap();
        let params = compile(&params, &p).unwrap();
        let before = doc.content().clone();
        let command = |name: &str| crate::Command::ApplyToSelection {
            name: "patch".into(),
            operation: SelectionOperation::SurfaceProfileNetwork {
                graph: name.into(),
                params: params.clone(),
            },
            output_prefix: Some("surface".into()),
        };
        assert!(
            doc.apply_commands("wrong-kind", vec![command("patch")], &mut Reference)
                .is_err()
        );
        assert_eq!(doc.content(), &before);
        doc.apply_commands("surface", vec![command("graph")], &mut Reference)
            .unwrap();
        assert!(!doc.resolve_selection("$surface.walls").unwrap().is_empty());
    }
}
