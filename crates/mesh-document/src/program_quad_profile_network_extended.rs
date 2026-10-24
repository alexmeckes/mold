//! Extended profiles retain independently bounded graph and station targets.
use serde::{Deserialize, Serialize};
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Params<T, S> {
    pub section: crate::program_quad_profile_network_curved::Params<T, S>,
    pub shoulder_spacing: Vec<S>,
}
pub type SelectionParams = Params<String, f64>;
pub type ProgramParams = Params<crate::program::Target, crate::program::Scalar>;
pub(crate) fn compile(
    params: &ProgramParams,
    p: &crate::program::Program,
) -> crate::Result<SelectionParams> {
    Ok(SelectionParams {
        section: crate::program_quad_profile_network_curved::compile(&params.section, p)?,
        shoulder_spacing: params
            .shoulder_spacing
            .iter()
            .map(|v| v.evaluate_f64(p))
            .collect::<crate::Result<_>>()?,
    })
}
impl SelectionParams {
    pub(crate) fn resolve(
        &self,
        c: &crate::Content,
    ) -> crate::Result<mesh_model::quad_profile_network::ExtendedParams> {
        Ok(mesh_model::quad_profile_network::ExtendedParams {
            section: self.section.resolve(c)?,
            shoulder_spacing: self.shoulder_spacing.clone(),
        })
    }
}
use crate::{
    Content, Result, SelectionOperation,
    program::{Edit, Target},
};
fn base(edit: &Edit) -> Option<Edit> {
    if let Edit::QuadProfileNetworkExtended { graph, params } = edit {
        Some(Edit::QuadProfileNetworkRefined {
            graph: graph.clone(),
            params: params.section.refined.clone(),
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
    if let Edit::QuadProfileNetworkExtended { graph, params } = edit {
        // Apply the shared bounds before returning references into the original edit.
        crate::program_quad_profile_network_refined::dependencies(&base(edit).unwrap())?;
        Ok(std::iter::once(graph)
            .chain(
                params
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
    if let (Some(base), SelectionOperation::QuadProfileNetworkExtended { graph, params }) =
        (base(edit), compiled)
    {
        let mut out = SelectionOperation::QuadProfileNetworkRefined {
            graph: graph.clone(),
            params: params.section.refined.clone(),
        };
        crate::program_quad_profile_network_refined::bind(&base, &mut out, c, step)?;
        if let SelectionOperation::QuadProfileNetworkRefined {
            graph: g,
            params: p,
        } = out
        {
            *graph = g;
            params.section.refined = p;
        }
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::program::{Program, Scalar};
    pub(crate) fn variant_program() -> Program {
        let mut v = serde_json::to_value(
            crate::program_quad_profile_network_curved::tests::variant_program(),
        )
        .unwrap();
        v["parameters"]["end_pole"]["value"] = serde_json::json!(0.375000000000123_f64);
        let op = &mut v["steps"].as_array_mut().unwrap().last_mut().unwrap()["action"]["operation"];
        op["kind"] = serde_json::json!("quad_profile_network_extended");
        let section = op["params"].take();
        op["params"] = serde_json::json!({"section":section,"shoulder_spacing":[]});
        serde_json::from_value(v).unwrap()
    }
    #[test]
    fn extended_scalar_controls_preserve_f64_and_exact_graph_bounds() {
        let p = variant_program();
        let crate::program::Action::Edit {
            target,
            operation: Edit::QuadProfileNetworkExtended { graph, mut params },
        } = p.steps.last().unwrap().action.clone()
        else {
            unreachable!()
        };
        let precise = 0.100000000000123_f64;
        params.shoulder_spacing = vec![Scalar::Literal(precise)];
        params.section.wall_profile[0].offset = Scalar::Literal(precise);
        params.section.wall_profile[0].depth = Scalar::Literal(-precise);
        params.section.end_blend.row_spacing[0] = Scalar::Literal(precise);
        params.section.end_blend.tip_slope = Scalar::Literal(-precise);
        params.section.end_blend.body_slope = Scalar::Literal(-precise);
        params.section.end_blend.pole = Scalar::Literal(precise);
        let params: ProgramParams =
            serde_json::from_str(&serde_json::to_string(&params).unwrap()).unwrap();
        let out = compile(&params, &p).unwrap();
        for value in [
            out.shoulder_spacing[0],
            out.section.wall_profile[0].offset,
            -out.section.wall_profile[0].depth,
            out.section.end_blend.row_spacing[0],
            -out.section.end_blend.tip_slope,
            -out.section.end_blend.body_slope,
            out.section.end_blend.pole,
        ] {
            assert_eq!(value.to_bits(), precise.to_bits());
        }
        let mut edit = Edit::QuadProfileNetworkExtended {
            graph,
            params: Box::new(params),
        };
        assert!(validate_targets(&edit, &target).is_ok());
        if let Edit::QuadProfileNetworkExtended { graph, .. } = &mut edit {
            graph.max_count = 2;
        }
        assert!(validate_targets(&edit, &target).is_ok());
        if let Edit::QuadProfileNetworkExtended { graph, .. } = &mut edit {
            graph.max_count = 33;
        }
        assert!(dependencies(&edit).is_err());
    }
    #[test]
    fn extended_station_dependencies_are_semantic_and_count_checked() {
        let p = variant_program();
        let crate::program::Action::Edit {
            operation: mut edit,
            ..
        } = p.steps.last().unwrap().action.clone()
        else {
            unreachable!()
        };
        if let Edit::QuadProfileNetworkExtended { params, .. } = &mut edit {
            params.section.refined.profile.stations.push(serde_json::from_value(serde_json::json!({
                "vertex":{"source":{"kind":"query","query":{"kind":"vertex_bounds","min":[0,0,0],"max":[0,0,0]}},"entity_kind":"vertex","min_count":1,"max_count":1},
                "width":0.100000000000123,"floor_width":0.050000000000123,"depth":-0.100000000000123
            })).unwrap());
        }
        assert_eq!(dependencies(&edit).unwrap().len(), 2);
        let Edit::QuadProfileNetworkExtended { params, .. } = &mut edit else {
            unreachable!()
        };
        params.section.refined.profile.stations[0].vertex.max_count = 2;
        assert!(dependencies(&edit).is_err());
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
    fn extended_profile_program_preview_replay_regeneration_native_and_rollback() {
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
            "vertices.end_grid_controls",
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
    fn extended_boundary_outlet_publishes_only_live_output_roles() {
        let mut text = String::new();
        for y in -6..=6 {
            for x in -6..=6 {
                text.push_str(&format!("v {x} {y} 0\n"));
            }
        }
        for y in 0..12 {
            for x in 0..12 {
                let a = y * 13 + x + 1;
                text.push_str(&format!("f {a} {} {} {}\n", a + 1, a + 14, a + 13));
            }
        }
        let source =
            mesh_model::obj::import_obj(&text, &mesh_model::obj::ImportOptions::default(), 1)
                .unwrap()
                .mesh;
        let edges = source
            .edges
            .iter()
            .filter(|(_, e)| {
                let [a, b] = e.vertices.map(|v| source.vertices[&v]);
                a[1] == 0. && b[1] == 0. && a[0] >= 0. && b[0] >= 0.
            })
            .map(|(id, _)| *id)
            .collect();
        let params=serde_json::from_value(serde_json::json!({"section":{
            "refined":{"profile":{"width":0.3125,"floor_width":0.25,"depth":-0.25,"support":[],"max_displacement":0.25,"stations":[],"cap":{"kind":"taper","length":0.25}},"floor_collar":0.09375,"shoulder_collar":0.0625,"cap_pole":null},
            "wall_profile":[{"offset":0.03125,"depth":-0.1875}],"end_blend":{"row_spacing":[],"tip_slope":0.,"body_slope":0.,"pole":0.375}},"shoulder_spacing":[]})).unwrap();
        let operation = mesh_model::Operation::QuadProfileNetworkExtended {
            faces: source.faces.keys().copied().collect(),
            edges,
            params,
        };
        let mut d = crate::Document::new(source).unwrap();
        d.apply_commands(
            "outlet",
            vec![crate::Command::Operation {
                operation,
                output_prefix: Some("outlet".into()),
            }],
            &mut Reference,
        )
        .unwrap();
        assert!(
            !d.resolve_selection("$outlet.vertices.mouths")
                .unwrap()
                .is_empty()
        );
        assert!(
            !d.resolve_selection("$outlet.vertices.shoulder_row_0")
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            crate::Document::from_json(&d.to_json().unwrap())
                .unwrap()
                .content(),
            d.content()
        );
    }
    #[test]
    fn named_extended_profile_resolves_faces_and_graph_atomically() {
        let mut p = variant_program();
        let step = p.steps.pop().unwrap();
        let crate::program::Action::Edit {
            target,
            operation: Edit::QuadProfileNetworkExtended { graph, params },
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
                    operation: SelectionOperation::QuadProfileNetworkExtended {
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
                operation: SelectionOperation::QuadProfileNetworkExtended {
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
