//! Scalar authored controls and count-checked loops for flexible quad connections.
use crate::{
    EntityKind, Result,
    program::{Edit, Program, Scalar, Target, failure, values},
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Bridge {
    pub first_anchor: [Scalar; 3],
    pub second_anchor: [Scalar; 3],
    pub anchor_tolerance: Scalar,
    #[serde(default)]
    pub transition_starts: Vec<usize>,
}
impl Bridge {
    pub(crate) fn compile(&self, p: &Program) -> Result<mesh_model::adaptive_quad_bridge::Params> {
        if self.transition_starts.len() > 32 {
            return Err(failure(
                None,
                "adaptive bridge exceeds 32 transition starts",
            ));
        }
        Ok(mesh_model::adaptive_quad_bridge::Params {
            first_anchor: values(&self.first_anchor, p)?,
            second_anchor: values(&self.second_anchor, p)?,
            anchor_tolerance: self.anchor_tolerance.evaluate(p)?,
            transition_starts: self.transition_starts.clone(),
        })
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Fill {
    pub boundary_anchor: [Scalar; 3],
    pub anchor_tolerance: Scalar,
    pub projection_normal: [Scalar; 3],
    pub spoke_lengths: Vec<u32>,
    #[serde(default)]
    pub center: Option<[Scalar; 3]>,
    pub iterations: u32,
    pub tolerance: Scalar,
    pub material: u32,
    #[serde(default)]
    pub reference: Option<mesh_model::character_topology::ReferenceSurface>,
}
impl Fill {
    pub(crate) fn compile(
        &self,
        p: &Program,
    ) -> Result<mesh_model::guided_irregular_quad_fill::Params> {
        if !(3..=5).contains(&self.spoke_lengths.len())
            || self.spoke_lengths.iter().any(|&n| !(1..=8).contains(&n))
        {
            return Err(failure(
                None,
                "guided fill requires 3..5 spoke lengths in 1..8",
            ));
        }
        Ok(mesh_model::guided_irregular_quad_fill::Params {
            boundary_anchor: values(&self.boundary_anchor, p)?,
            anchor_tolerance: self.anchor_tolerance.evaluate(p)?,
            projection_normal: values(&self.projection_normal, p)?,
            spoke_lengths: self.spoke_lengths.clone(),
            center: self.center.as_ref().map(|v| values(v, p)).transpose()?,
            iterations: self.iterations,
            tolerance: self.tolerance.evaluate(p)?,
            material: self.material,
            reference: self.reference.clone(),
        })
    }
}

pub(crate) fn validate_targets(edit: &Edit, primary: &Target) -> Result<()> {
    let check = |target: &Target, min| {
        if target.entity_kind != EntityKind::Edge || target.min_count < min || target.max_count > 64
        {
            Err(failure(
                None,
                format!("flexible quad connection requires {min}..64 count-checked edges"),
            ))
        } else {
            Ok(())
        }
    };
    match edit {
        Edit::AdaptiveQuadBridge { second, .. } => {
            check(primary, 4)?;
            check(second, 4)?;
        }
        Edit::GuidedIrregularQuadFill { .. } => check(primary, 6)?,
        _ => {}
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::{Command, Document, Executor};
    use mesh_model::{OperationPlan, PolyMesh, evaluate_reference};
    use serde_json::{Value, json};

    struct Reference;
    impl Executor for Reference {
        fn backend_name(&self) -> &str {
            "test-reference"
        }
        fn execute(&mut self, plan: &OperationPlan) -> std::result::Result<PolyMesh, String> {
            evaluate_reference(plan).map_err(|e| e.to_string())
        }
    }
    fn output(step: &str, role: &str, kind: &str, count: usize) -> Value {
        json!({"source":{"kind":"output","step":step,"role":role},"entity_kind":kind,"min_count":count,"max_count":count})
    }
    fn boundary(step: &str, faces: usize, edges: usize) -> Value {
        json!({"source":{"kind":"boundary_edges","target":output(step,"faces","face",faces)},"entity_kind":"edge","min_count":edges,"max_count":edges})
    }
    pub(crate) fn variant_program(kind: &str) -> Program {
        let steps = if kind == "adaptive_quad_bridge" {
            json!([
                {"name":"first","action":{"kind":"game_surface","surface":{"kind":"disc","radius":1,"segments":4},"origin":[0,0,0],"material":3}},
                {"name":"orient","action":{"kind":"edit","target":{"source":{"kind":"query","query":{"kind":"vertex_bounds","min":[-1.01,-1.01,0],"max":[1.01,1.01,0]}},"entity_kind":"vertex","min_count":5,"max_count":5},"operation":{"kind":"transform","matrix":[[1,0,0],[0,-1,0],[0,0,-1]],"offset":[0,0,0]}}},
                {"name":"second","action":{"kind":"game_surface","surface":{"kind":"disc","radius":1,"segments":6},"origin":[0,0,{"parameter":"control"}],"material":3}},
                {"name":"result","action":{"kind":"edit","target":boundary("first",4,4),"operation":{"kind":kind,"second":boundary("second",6,6),"params":{"first_anchor":[1,0,0],"second_anchor":[1,0,{"parameter":"control"}],"anchor_tolerance":0.0001}}}}
            ])
        } else {
            json!([
                {"name":"rim","action":{"kind":"game_surface","surface":{"kind":"ring","outer_radius":2,"inner_radius":1,"segments":8},"origin":[0,0,0],"material":3}},
                {"name":"result","action":{"kind":"edit","target":{"source":{"kind":"query","query":{"kind":"edge_bounds","min":[-1.01,-1.01,0],"max":[1.01,1.01,0],"mode":"contained"}},"entity_kind":"edge","min_count":8,"max_count":8},"operation":{"kind":kind,"params":{"boundary_anchor":[1,0,0],"anchor_tolerance":0.0001,"projection_normal":[0,0,1],"spoke_lengths":[1,1,1,1],"center":[0,0,{"parameter":"control","scale":0.05}],"iterations":4096,"tolerance":0.0001,"material":3}}}}
            ])
        };
        serde_json::from_value(
            json!({"version":1,"parameters":{"control":{"value":2,"min":1,"max":3}},"steps":steps}),
        )
        .unwrap()
    }

    #[test]
    fn flexible_quad_programs_preview_regenerate_replay_history_and_native_continue() {
        for kind in ["adaptive_quad_bridge", "guided_irregular_quad_fill"] {
            let command = Command::DefineProgram {
                program: variant_program(kind),
            };
            let mut document = Document::new(PolyMesh::default()).unwrap();
            let before = document.content().clone();
            let prepared = document
                .prepare_commands(kind, vec![command.clone()], &mut Reference)
                .unwrap_or_else(|e| panic!("{kind}: {e:?}"));
            assert_eq!(document.content(), &before);
            assert_eq!(document.revision(), 0);
            let preview = prepared.preview().clone();
            document.commit(prepared).unwrap();
            assert_eq!(document.content(), &preview);
            assert!(
                document
                    .apply_commands(kind, vec![command], &mut Reference)
                    .unwrap()
                    .replayed
            );
            let mut reopened = Document::from_json(&document.to_json().unwrap()).unwrap();
            let update = vec![Command::SetParameters {
                values: [("control".into(), 2.5)].into(),
            }];
            for d in [&mut document, &mut reopened] {
                d.apply_commands("update", update.clone(), &mut Reference)
                    .unwrap();
                assert_ne!(d.mesh().vertices, preview.mesh.vertices);
                assert!(
                    !d.resolve_selection(if kind == "adaptive_quad_bridge" {
                        "$result.bridge"
                    } else {
                        "$result.fill"
                    })
                    .unwrap()
                    .is_empty()
                );
            }
            assert_eq!(document.content(), reopened.content());
            let changed = document.content().clone();
            document.undo().unwrap();
            assert_eq!(document.content(), &preview);
            document.redo().unwrap();
            assert_eq!(document.content(), &changed);
        }
    }

    #[test]
    fn named_selection_connections_preview_commit_and_undo() {
        for kind in ["adaptive_quad_bridge", "guided_irregular_quad_fill"] {
            let mut p = variant_program(kind);
            let result = p.steps.pop().unwrap();
            let crate::program::Action::Edit { target, operation } = result.action else {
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
            let mut commands = vec![Command::SetSelection {
                name: "first".into(),
                selection: target.resolve(d.content(), "result").unwrap(),
            }];
            let selection_operation = match operation {
                Edit::AdaptiveQuadBridge { second, params } => {
                    commands.push(Command::SetSelection {
                        name: "second".into(),
                        selection: second.resolve(d.content(), "result").unwrap(),
                    });
                    crate::SelectionOperation::AdaptiveQuadBridge {
                        second: "second".into(),
                        params: Box::new(params.compile(&p).unwrap()),
                    }
                }
                Edit::GuidedIrregularQuadFill { params } => {
                    crate::SelectionOperation::GuidedIrregularQuadFill {
                        params: Box::new(params.compile(&p).unwrap()),
                    }
                }
                _ => unreachable!(),
            };
            commands.push(Command::ApplyToSelection {
                name: "first".into(),
                operation: selection_operation,
                output_prefix: Some("connected".into()),
            });
            let before = d.content().clone();
            let prepared = d
                .prepare_commands("connect", commands, &mut Reference)
                .unwrap();
            assert_eq!(d.content(), &before);
            d.commit(prepared).unwrap();
            assert!(
                !d.resolve_selection(if kind == "adaptive_quad_bridge" {
                    "$connected.bridge"
                } else {
                    "$connected.fill"
                })
                .unwrap()
                .is_empty()
            );
            assert_eq!(
                Document::from_json(&d.to_json().unwrap())
                    .unwrap()
                    .content(),
                d.content()
            );
            d.undo().unwrap();
            assert_eq!(d.content(), &before);
        }
    }

    #[test]
    fn bridge_replacement_resolves_both_loops_again_after_upstream_topology_changes() {
        let mut d = Document::new(PolyMesh::default()).unwrap();
        let original = variant_program("adaptive_quad_bridge");
        d.apply_commands(
            "initial",
            vec![Command::DefineProgram {
                program: original.clone(),
            }],
            &mut Reference,
        )
        .unwrap();
        assert_eq!(
            d.resolve_selection("$result.vertices.first").unwrap().len(),
            4
        );
        assert_eq!(
            d.resolve_selection("$result.vertices.second")
                .unwrap()
                .len(),
            6
        );
        let mut changed = serde_json::to_value(original).unwrap();
        changed["steps"][0]["action"]["surface"]["segments"] = json!(6);
        changed["steps"][1]["action"]["target"]["min_count"] = json!(7);
        changed["steps"][1]["action"]["target"]["max_count"] = json!(7);
        changed["steps"][2]["action"]["surface"]["segments"] = json!(8);
        changed["steps"][3]["action"]["target"] = boundary("first", 6, 6);
        changed["steps"][3]["action"]["operation"]["second"] = boundary("second", 8, 8);
        d.apply_commands(
            "replace",
            vec![Command::ReplaceProgram {
                program: serde_json::from_value(changed).unwrap(),
            }],
            &mut Reference,
        )
        .unwrap();
        assert_eq!(
            d.resolve_selection("$result.vertices.first").unwrap().len(),
            6
        );
        assert_eq!(
            d.resolve_selection("$result.vertices.second")
                .unwrap()
                .len(),
            8
        );
        assert_eq!(
            Document::from_json(&d.to_json().unwrap())
                .unwrap()
                .content(),
            d.content()
        );
    }

    #[test]
    fn every_authored_float_control_accepts_parameters() {
        let p = variant_program("adaptive_quad_bridge");
        let value = json!({"parameter":"control","scale":0.01});
        let triple = json!([value.clone(), value.clone(), value.clone()]);
        let bridge: Bridge = serde_json::from_value(json!({"first_anchor":triple,"second_anchor":triple,"anchor_tolerance":value,"transition_starts":[0]})).unwrap();
        let bridge = bridge.compile(&p).unwrap();
        assert_eq!(bridge.first_anchor, [0.02; 3]);
        assert_eq!(bridge.second_anchor, [0.02; 3]);
        assert_eq!(bridge.anchor_tolerance, 0.02);
        let fill: Fill = serde_json::from_value(json!({"boundary_anchor":triple,"anchor_tolerance":value,"projection_normal":triple,"spoke_lengths":[1,1,1],"center":triple,"iterations":20,"tolerance":value,"material":3})).unwrap();
        let fill = fill.compile(&p).unwrap();
        assert_eq!(fill.boundary_anchor, [0.02; 3]);
        assert_eq!(fill.projection_normal, [0.02; 3]);
        assert_eq!(fill.center, Some([0.02; 3]));
        assert_eq!(fill.anchor_tolerance, 0.02);
        assert_eq!(fill.tolerance, 0.02);
    }

    #[test]
    fn bridge_secondary_targets_reject_wrong_kind_count_and_future_dependencies_atomically() {
        let program = serde_json::to_value(variant_program("adaptive_quad_bridge")).unwrap();
        for mode in 0..4 {
            let mut invalid = program.clone();
            let target = &mut invalid["steps"][3]["action"]["operation"]["second"];
            match mode {
                0 => target["entity_kind"] = json!("face"),
                1 => target["min_count"] = json!(0),
                2 => {
                    target["min_count"] = json!(7);
                    target["max_count"] = json!(7);
                }
                _ => target["source"] = json!({"kind":"output","step":"future","role":"faces"}),
            }
            let mut document = Document::new(PolyMesh::default()).unwrap();
            let before = document.content().clone();
            let result = document.apply_commands(
                "invalid",
                vec![Command::DefineProgram {
                    program: serde_json::from_value(invalid).unwrap(),
                }],
                &mut Reference,
            );
            assert!(result.is_err(), "mode {mode}");
            assert_eq!(document.content(), &before);
            assert_eq!(document.revision(), 0);
        }
    }

    #[test]
    fn late_connection_failure_rolls_back_upstream_geometry_and_selections() {
        for kind in ["adaptive_quad_bridge", "guided_irregular_quad_fill"] {
            let mut program = serde_json::to_value(variant_program(kind)).unwrap();
            let params = &mut program["steps"].as_array_mut().unwrap().last_mut().unwrap()["action"]
                ["operation"]["params"];
            if kind == "adaptive_quad_bridge" {
                params["first_anchor"] = json!([1000000, 0, 0]);
            } else {
                params["anchor_tolerance"] = json!(100);
            }
            let mut document = Document::new(PolyMesh::default()).unwrap();
            let before = document.content().clone();
            assert!(
                document
                    .apply_commands(
                        "invalid",
                        vec![Command::DefineProgram {
                            program: serde_json::from_value(program).unwrap()
                        }],
                        &mut Reference
                    )
                    .is_err()
            );
            assert_eq!(document.content(), &before);
            assert_eq!(document.revision(), 0);
        }
    }
}
