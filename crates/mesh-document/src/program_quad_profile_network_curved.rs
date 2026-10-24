//! Curved profiles retain independent count-checked graph and section targets.
use crate::{
    Content, Result, SelectionOperation,
    program::{Edit, Program, Scalar, Target},
};
use serde::{Deserialize, Serialize};
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Params<T, S> {
    pub refined: crate::program_quad_profile_network_refined::Params<T, S>,
    pub wall_profile: Vec<mesh_model::quad_profile_network::WallKnot<S>>,
    pub end_blend: mesh_model::quad_profile_network::EndBlend<S>,
}
pub type SelectionParams = Params<String, f64>;
pub type ProgramParams = Params<Target, Scalar>;
pub(crate) fn compile(params: &ProgramParams, p: &Program) -> Result<SelectionParams> {
    Ok(SelectionParams {
        refined: crate::program_quad_profile_network_refined::compile(&params.refined, p)?,
        wall_profile: params
            .wall_profile
            .iter()
            .map(|k| {
                Ok(mesh_model::quad_profile_network::WallKnot {
                    offset: k.offset.evaluate_f64(p)?,
                    depth: k.depth.evaluate_f64(p)?,
                })
            })
            .collect::<Result<_>>()?,
        end_blend: mesh_model::quad_profile_network::EndBlend {
            row_spacing: params
                .end_blend
                .row_spacing
                .iter()
                .map(|v| v.evaluate_f64(p))
                .collect::<Result<_>>()?,
            tip_slope: params.end_blend.tip_slope.evaluate_f64(p)?,
            body_slope: params.end_blend.body_slope.evaluate_f64(p)?,
            pole: params.end_blend.pole.evaluate_f64(p)?,
        },
    })
}
fn base(edit: &Edit) -> Option<Edit> {
    if let Edit::QuadProfileNetworkCurved { graph, params } = edit {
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
        if let Edit::QuadProfileNetworkCurved { graph, .. } = edit
            && (graph.min_count != 1 || graph.max_count != 1)
        {
            return Err(crate::program::failure(
                None,
                "curved profile requires exactly one count-checked graph edge",
            ));
        }
    }
    Ok(())
}
pub(crate) fn dependencies(edit: &Edit) -> Result<Vec<&Target>> {
    if let Edit::QuadProfileNetworkCurved { graph, params } = edit {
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
    if let (Some(base), SelectionOperation::QuadProfileNetworkCurved { graph, params }) =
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
impl SelectionParams {
    pub(crate) fn resolve(
        &self,
        c: &Content,
    ) -> Result<mesh_model::quad_profile_network::CurvedParams> {
        Ok(mesh_model::quad_profile_network::CurvedParams {
            refined: self.refined.resolve(c)?,
            wall_profile: self.wall_profile.clone(),
            end_blend: self.end_blend.clone(),
        })
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    pub(crate) fn direct_params() -> serde_json::Value {
        let mut refined = crate::program_quad_profile_network_refined::tests::direct_params();
        refined["profile"]["support"] = serde_json::json!([]);
        refined["profile"]["stations"] = serde_json::json!([]);
        refined["profile"]["cap"] = serde_json::json!({"kind":"taper","length":0.5});
        serde_json::json!({"refined":refined,"wall_profile":[{"offset":0.0625,"depth":-0.125}],"end_blend":{"row_spacing":[0.25,0.5],"tip_slope":0.,"body_slope":0.,"pole":0.5}})
    }
    pub(crate) fn variant_program() -> Program {
        let request: serde_json::Value =
            include_str!("../../../docs/examples/transition-receiver.jsonl")
                .lines()
                .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
                .find(|v| v["command"] == "apply")
                .unwrap();
        let mut value = request["commands"][0]["program"].clone();
        value["parameters"]["end_pole"] = serde_json::json!({"value":0.375,"min":0.25,"max":0.75});
        let steps = value["steps"].as_array_mut().unwrap();
        let rib = steps.iter().position(|s| s["name"] == "rib").unwrap();
        steps.truncate(rib + 1);
        let op = &mut steps[rib]["action"]["operation"];
        op["kind"] = serde_json::json!("quad_profile_network_curved");
        let mut refined = op["params"].take();
        refined["cap_pole"] = serde_json::Value::Null;
        op["params"] = serde_json::json!({"refined":refined,"wall_profile":[{"offset":0.03125,"depth":0.1875}],"end_blend":{"row_spacing":[0.25],"body_slope":0.,"tip_slope":0.,"pole":{"parameter":"end_pole"}}});
        serde_json::from_value(value).unwrap()
    }
    #[test]
    fn curved_scalar_controls_preserve_f64_and_exact_graph_bounds() {
        let p = variant_program();
        let crate::program::Action::Edit {
            target,
            operation: Edit::QuadProfileNetworkCurved { graph, mut params },
        } = p.steps.last().unwrap().action.clone()
        else {
            unreachable!()
        };
        let precise = 0.100000000000123_f64;
        params.wall_profile[0].offset = Scalar::Literal(precise);
        params.wall_profile[0].depth = Scalar::Literal(-precise);
        params.end_blend.row_spacing[0] = Scalar::Literal(precise);
        params.end_blend.tip_slope = Scalar::Literal(-precise);
        params.end_blend.body_slope = Scalar::Literal(-precise);
        params.end_blend.pole = Scalar::Literal(precise);
        let params: ProgramParams =
            serde_json::from_str(&serde_json::to_string(&params).unwrap()).unwrap();
        let out = compile(&params, &p).unwrap();
        for value in [
            out.wall_profile[0].offset,
            -out.wall_profile[0].depth,
            out.end_blend.row_spacing[0],
            -out.end_blend.tip_slope,
            -out.end_blend.body_slope,
            out.end_blend.pole,
        ] {
            assert_eq!(value.to_bits(), precise.to_bits());
        }
        let mut edit = Edit::QuadProfileNetworkCurved {
            graph,
            params: Box::new(params),
        };
        assert!(validate_targets(&edit, &target).is_ok());
        if let Edit::QuadProfileNetworkCurved { graph, .. } = &mut edit {
            graph.max_count = 2;
        }
        assert!(validate_targets(&edit, &target).is_err());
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
    fn curved_profile_program_preview_replay_regeneration_native_and_rollback() {
        let program = variant_program();
        let command = crate::Command::DefineProgram { program };
        let mut document = crate::Document::new(mesh_model::PolyMesh::default()).unwrap();
        let before = document.content().clone();
        let preview = document
            .prepare_commands("curved", vec![command.clone()], &mut Reference)
            .unwrap();
        assert_eq!(document.content(), &before);
        document.commit(preview).unwrap();
        assert!(
            document
                .apply_commands("curved", vec![command], &mut Reference)
                .unwrap()
                .replayed
        );
        for role in [
            "faces",
            "walls",
            "tapers",
            "floor_collar",
            "shoulder_collar",
            "vertices.cap_poles",
        ] {
            assert!(
                !document
                    .resolve_selection(&format!("$rib.{role}"))
                    .unwrap()
                    .is_empty(),
                "{role}"
            );
        }
        let original_mesh = document.content().mesh.clone();
        let mut reopened = crate::Document::from_json(&document.to_json().unwrap()).unwrap();
        for doc in [&mut document, &mut reopened] {
            doc.apply_commands(
                "regenerate",
                vec![crate::Command::SetParameters {
                    values: [("end_pole".into(), 0.5)].into(),
                }],
                &mut Reference,
            )
            .unwrap();
        }
        assert_eq!(document.content(), reopened.content());
        let points = |mesh: &mesh_model::PolyMesh| {
            mesh.vertices
                .values()
                .map(|q| q.map(f32::to_bits))
                .collect::<std::collections::BTreeSet<_>>()
        };
        assert_ne!(points(&document.content().mesh), points(&original_mesh));
        assert_eq!(
            document.content().mesh.faces.len(),
            original_mesh.faces.len()
        );
        assert_eq!(
            document.content().mesh.edges.len(),
            original_mesh.edges.len()
        );
        assert_eq!(
            document.content().mesh.vertices.len(),
            original_mesh.vertices.len()
        );
        assert!(
            document
                .content()
                .mesh
                .faces
                .values()
                .all(|face| face.vertices.len() == 4)
        );
        let before = document.content().clone();
        let revision = document.revision();
        assert!(
            document
                .apply_commands(
                    "bad",
                    vec![crate::Command::SetParameters {
                        values: [("width".into(), 1.)].into()
                    }],
                    &mut Reference
                )
                .is_err()
        );
        assert_eq!(document.content(), &before);
        assert_eq!(document.revision(), revision);
        document.undo().unwrap();
        document.redo().unwrap();
        assert_eq!(document.content(), &before);
    }
    #[test]
    fn named_curved_profile_resolves_faces_and_graph_atomically() {
        let mut p = variant_program();
        let step = p.steps.pop().unwrap();
        let crate::program::Action::Edit {
            target,
            operation: Edit::QuadProfileNetworkCurved { graph, params },
        } = step.action
        else {
            unreachable!()
        };
        let mut d = crate::Document::new(mesh_model::PolyMesh::default()).unwrap();
        d.apply_commands(
            "base",
            vec![
                crate::Command::DefineProgram { program: p.clone() },
                crate::Command::BakeProgram {},
            ],
            &mut Reference,
        )
        .unwrap();
        let faces = target.resolve(d.content(), "rib").unwrap();
        let edges = graph.resolve(d.content(), "rib").unwrap();
        d.apply_commands(
            "names",
            vec![
                crate::Command::SetSelection {
                    name: "patch".into(),
                    selection: faces,
                },
                crate::Command::SetSelection {
                    name: "graph".into(),
                    selection: edges,
                },
            ],
            &mut Reference,
        )
        .unwrap();
        let params = compile(&params, &p).unwrap();
        let before = d.content().clone();
        assert!(
            d.apply_commands(
                "bad-kind",
                vec![crate::Command::ApplyToSelection {
                    name: "patch".into(),
                    operation: SelectionOperation::QuadProfileNetworkCurved {
                        graph: "patch".into(),
                        params: params.clone()
                    },
                    output_prefix: Some("curved".into())
                }],
                &mut Reference
            )
            .is_err()
        );
        assert_eq!(d.content(), &before);
        d.apply_commands(
            "named",
            vec![crate::Command::ApplyToSelection {
                name: "patch".into(),
                operation: SelectionOperation::QuadProfileNetworkCurved {
                    graph: "graph".into(),
                    params,
                },
                output_prefix: Some("curved".into()),
            }],
            &mut Reference,
        )
        .unwrap();
        assert!(!d.resolve_selection("$curved.walls").unwrap().is_empty());
        assert_eq!(
            crate::Document::from_json(&d.to_json().unwrap())
                .unwrap()
                .content(),
            d.content()
        );
    }
}
