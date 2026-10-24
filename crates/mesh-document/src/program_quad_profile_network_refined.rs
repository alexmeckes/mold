//! Refined profiles retain independent count-checked graph and section targets.
use crate::{
    Content, Result, SelectionOperation,
    program::{Edit, Program, Scalar, Target},
};
use serde::{Deserialize, Serialize};
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Params<T, S> {
    pub profile: crate::program_quad_profile_network::Params<T, S>,
    pub floor_collar: S,
    pub shoulder_collar: S,
    pub cap_pole: Option<S>,
}
pub type SelectionParams = Params<String, f64>;
pub type ProgramParams = Params<Target, Scalar>;
pub(crate) fn compile(params: &ProgramParams, p: &Program) -> Result<SelectionParams> {
    Ok(SelectionParams {
        profile: crate::program_quad_profile_network::compile(&params.profile, p)?,
        floor_collar: params.floor_collar.evaluate_f64(p)?,
        shoulder_collar: params.shoulder_collar.evaluate_f64(p)?,
        cap_pole: params
            .cap_pole
            .as_ref()
            .map(|v| v.evaluate_f64(p))
            .transpose()?,
    })
}
fn base(edit: &Edit) -> Option<Edit> {
    if let Edit::QuadProfileNetworkRefined { graph, params } = edit {
        Some(Edit::QuadProfileNetwork {
            graph: graph.clone(),
            params: params.profile.clone(),
        })
    } else {
        None
    }
}
pub(crate) fn validate_targets(edit: &Edit, target: &Target) -> Result<()> {
    if let Some(base) = base(edit) {
        crate::program_quad_profile_network::validate_targets(&base, target)?;
    }
    Ok(())
}
pub(crate) fn dependencies(edit: &Edit) -> Result<Vec<&Target>> {
    if let Edit::QuadProfileNetworkRefined { graph, params } = edit {
        // Apply the shared bounds before returning references into the original edit.
        crate::program_quad_profile_network::dependencies(&base(edit).unwrap())?;
        Ok(std::iter::once(graph)
            .chain(params.profile.stations.iter().map(|s| &s.vertex))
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
    if let (Some(base), SelectionOperation::QuadProfileNetworkRefined { graph, params }) =
        (base(edit), compiled)
    {
        let mut out = SelectionOperation::QuadProfileNetwork {
            graph: graph.clone(),
            params: params.profile.clone(),
        };
        crate::program_quad_profile_network::bind(&base, &mut out, c, step)?;
        if let SelectionOperation::QuadProfileNetwork {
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
impl SelectionParams {
    pub(crate) fn resolve(
        &self,
        c: &Content,
    ) -> Result<mesh_model::quad_profile_network::RefinedParams> {
        Ok(mesh_model::quad_profile_network::RefinedParams {
            profile: self.profile.resolve(c)?,
            floor_collar: self.floor_collar,
            shoulder_collar: self.shoulder_collar,
            cap_pole: self.cap_pole,
        })
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::{Command, Document, Executor};
    use mesh_model::{OperationPlan, PolyMesh, evaluate_reference};
    struct Reference;
    impl Executor for Reference {
        fn backend_name(&self) -> &str {
            "test-reference"
        }
        fn execute(&mut self, p: &OperationPlan) -> std::result::Result<PolyMesh, String> {
            evaluate_reference(p).map_err(|e| e.to_string())
        }
    }
    pub(crate) fn direct_params() -> serde_json::Value {
        serde_json::json!({"profile":crate::program_quad_profile_network::tests::direct_params(),"floor_collar":0.03125,"shoulder_collar":0.03125,"cap_pole":null})
    }
    pub(crate) fn variant_program() -> Program {
        let mut value =
            serde_json::to_value(crate::program_quad_profile_network::tests::variant_program())
                .unwrap();
        let op = &mut value["steps"][1]["action"]["operation"];
        op["kind"] = serde_json::json!("quad_profile_network_refined");
        let profile = op["params"].take();
        op["params"] = serde_json::json!({"profile":profile,"floor_collar":0.03125,"shoulder_collar":0.03125,"cap_pole":null});
        serde_json::from_value(value).unwrap()
    }
    #[test]
    fn refined_profile_preview_replay_regeneration_history_and_native_continuation() {
        let p = variant_program();
        let command = Command::DefineProgram { program: p.clone() };
        let mut d = Document::new(PolyMesh::default()).unwrap();
        let before = d.content().clone();
        let preview = d
            .prepare_commands("profile", vec![command.clone()], &mut Reference)
            .unwrap();
        assert_eq!(d.content(), &before);
        drop(preview);
        assert_eq!(d.content(), &before);
        let preview = d
            .prepare_commands("profile", vec![command.clone()], &mut Reference)
            .unwrap();
        d.commit(preview).unwrap();
        for role in [
            "floor",
            "walls",
            "shoulders",
            "junctions",
            "caps",
            "floor_collar",
            "shoulder_collar",
            "edges.floor_collar",
            "vertices.shoulder_collar",
            "edges.profile_0",
            "vertices.profile_0",
        ] {
            assert!(
                !d.resolve_selection(&format!("$profile.{role}"))
                    .unwrap()
                    .is_empty(),
                "{role}"
            );
        }
        assert!(
            d.apply_commands("profile", vec![command], &mut Reference)
                .unwrap()
                .replayed
        );
        let mut reopened = Document::from_json(&d.to_json().unwrap()).unwrap();
        let parameter = p.parameters.iter().next().unwrap();
        let value = (parameter.1.value + parameter.1.max) / 2.;
        for doc in [&mut d, &mut reopened] {
            doc.apply_commands(
                "update",
                vec![Command::SetParameters {
                    values: [(parameter.0.clone(), value)].into(),
                }],
                &mut Reference,
            )
            .unwrap();
        }
        assert_eq!(d.content(), reopened.content());
        let content = d.content().clone();
        let revision = d.revision();
        assert!(
            d.apply_commands(
                "bad",
                vec![Command::SetParameters {
                    values: [(parameter.0.clone(), parameter.1.max + 1.)].into()
                }],
                &mut Reference
            )
            .is_err()
        );
        assert_eq!(d.content(), &content);
        assert_eq!(d.revision(), revision);
        d.undo().unwrap();
        d.redo().unwrap();
        assert_eq!(d.content(), &content);
    }
    #[test]
    fn refined_scalar_controls_preserve_bits_and_independent_target_bounds() {
        let p = variant_program();
        let crate::program::Action::Edit {
            target,
            operation: Edit::QuadProfileNetworkRefined { graph, mut params },
        } = p.steps[1].action.clone()
        else {
            unreachable!()
        };
        let precise = 0.100000000000123_f64;
        params.floor_collar = Scalar::Literal(precise);
        params.shoulder_collar = Scalar::Literal(precise);
        params.cap_pole = Some(Scalar::Literal(precise));
        let params: ProgramParams =
            serde_json::from_str(&serde_json::to_string(&params).unwrap()).unwrap();
        let out = compile(&params, &p).unwrap();
        for v in [out.floor_collar, out.shoulder_collar, out.cap_pole.unwrap()] {
            assert_eq!(v.to_bits(), precise.to_bits());
        }
        let mut edit = Edit::QuadProfileNetworkRefined { graph, params };
        assert!(validate_targets(&edit, &target).is_ok());
        assert!(dependencies(&edit).is_ok());
        if let Edit::QuadProfileNetworkRefined { graph, .. } = &mut edit {
            graph.max_count = 33;
        }
        assert!(dependencies(&edit).is_err());
    }
    #[test]
    fn named_refined_profile_network_resolves_independent_face_and_edge_selections_atomically() {
        let mut p = variant_program();
        let step = p.steps.pop().unwrap();
        let crate::program::Action::Edit {
            target,
            operation: Edit::QuadProfileNetworkRefined { graph, params },
        } = step.action
        else {
            unreachable!()
        };
        let mut d = Document::new(PolyMesh::default()).unwrap();
        d.apply_commands(
            "base",
            vec![
                Command::DefineProgram { program: p.clone() },
                Command::BakeProgram {},
            ],
            &mut Reference,
        )
        .unwrap();
        let faces = target.resolve(d.content(), "profile").unwrap();
        let edges = graph.resolve(d.content(), "profile").unwrap();
        d.apply_commands(
            "names",
            vec![
                Command::SetSelection {
                    name: "patch".into(),
                    selection: faces,
                },
                Command::SetSelection {
                    name: "graph".into(),
                    selection: edges,
                },
            ],
            &mut Reference,
        )
        .unwrap();
        let params = compile(&params, &p).unwrap();
        let before = d.content().clone();
        let mut bad = params.clone();
        bad.profile.floor_width = bad.profile.width;
        let revision = d.revision();
        assert!(
            d.apply_commands(
                "bad-profile",
                vec![
                    Command::SetSelection {
                        name: "must_rollback".into(),
                        selection: crate::Selection::faces([]),
                    },
                    Command::ApplyToSelection {
                        name: "patch".into(),
                        operation: SelectionOperation::QuadProfileNetworkRefined {
                            graph: "graph".into(),
                            params: bad
                        },
                        output_prefix: Some("profile".into())
                    }
                ],
                &mut Reference
            )
            .is_err()
        );
        assert_eq!(d.content(), &before);
        assert_eq!(d.revision(), revision);
        assert!(
            d.apply_commands(
                "bad-kind",
                vec![Command::ApplyToSelection {
                    name: "patch".into(),
                    operation: SelectionOperation::QuadProfileNetworkRefined {
                        graph: "patch".into(),
                        params: params.clone()
                    },
                    output_prefix: Some("profile".into())
                }],
                &mut Reference
            )
            .is_err()
        );
        assert_eq!(d.content(), &before);
        d.apply_commands(
            "profile",
            vec![Command::ApplyToSelection {
                name: "patch".into(),
                operation: SelectionOperation::QuadProfileNetworkRefined {
                    graph: "graph".into(),
                    params,
                },
                output_prefix: Some("profile".into()),
            }],
            &mut Reference,
        )
        .unwrap();
        assert!(!d.resolve_selection("$profile.faces").unwrap().is_empty());
        assert_eq!(
            Document::from_json(&d.to_json().unwrap())
                .unwrap()
                .content(),
            d.content()
        );
    }
}
